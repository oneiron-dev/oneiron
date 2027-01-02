//! The MCP HTTP protected-resource boundary (`mcp-http-protected-resource`) and narrow loopback
//! single-POST server (`mcp-loopback-post-at-one-address`): serves static protected-resource
//! metadata on `GET` at its standard address, enforces per-request admission and transport rules
//! on `POST` at the configured endpoint (serving both `2026-07-28` and old-style `initialize`
//! clients), takes binary artifact uploads at `/media/v1/artifacts` and `/media/v1/uploads`, and
//! wraps only host-supplied loopback TCP listeners with per-request `talk.lead.defaults`
//! (`mcp.http_*`) limits. No automatic bind, login service, token minting, session id, SSE stream,
//! or credential caching lives here.

mod access;
pub mod books;
pub mod media;
mod post;
mod routes;

pub use access::{Access, Resource, Seat, Token};
pub use media::{
    DEFAULT_MEDIA_CACHE_VERSION, MAX_MEDIA_UPLOAD_BYTES, MEDIA_ARTIFACTS_PREFIX,
    MEDIA_ARTIFACTS_UPLOAD_PATH, MEDIA_UPLOADS_PATH, MEDIA_UPLOADS_PREFIX, MediaError, MediaFormat,
    MediaRequest, MediaResolver, MediaVariant, ResolvedMedia, canonical_etag, canonical_etag_parts,
    canonical_etag_parts_versioned,
};
pub use post::{
    DEFAULT_HTTP_BODY_BYTES, DEFAULT_HTTP_HEADER_BYTES, DEFAULT_HTTP_IO_TIMEOUT, Limits,
    LoopbackServer, serve_verified_books_stream, serve_verified_stream,
};

use access::Configured;
use routes::{Mode, denied_response, handle_configured, handle_configured_wire};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};
use std::fmt;

/// One incoming HTTP request: method, origin-form target, wire-order headers, and text body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    pub method: &'a str,
    pub target: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a str,
}

/// One incoming HTTP request whose body is raw bytes: what a binary upload route is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireRequest<'a> {
    pub method: &'a str,
    pub target: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a [u8],
}

impl<'a> From<Request<'a>> for WireRequest<'a> {
    fn from(request: Request<'a>) -> Self {
        Self {
            method: request.method,
            target: request.target,
            headers: request.headers,
            body: request.body.as_bytes(),
        }
    }
}

/// One outgoing HTTP response: status code, wire headers, and text body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Outgoing HTTP response payload: UTF-8 text/JSON or raw binary bytes (zero JSON-array encoding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResponseBody {
    Text(String),
    Bytes(Vec<u8>),
}

impl ResponseBody {
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes.as_slice(),
        }
    }

    pub fn len(&self) -> usize {
        self.as_bytes().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Outgoing HTTP response supporting both UTF-8 text/JSON and zero-copy raw binary media streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: ResponseBody,
}

impl From<Response> for WireResponse {
    fn from(resp: Response) -> Self {
        Self {
            status: resp.status,
            headers: resp.headers,
            body: ResponseBody::Text(resp.body),
        }
    }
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
    handle_configured(&configured, request, now, access, Mode::ProtectedResource)
}

/// Handle one HTTP request against `host`, returning a [`WireResponse`] that streams raw binary
/// media bytes directly for `/media/v1/artifacts/<blob_hash_hex>` without UTF-8 or JSON-array
/// encoding.
pub fn handle_wire(
    host: &Resource,
    request: Request<'_>,
    now: u64,
    access: &mut dyn Access,
) -> WireResponse {
    handle_wire_bytes(host, request.into(), now, access)
}

/// Like [`handle_wire`], for a request whose body need not be UTF-8: the binary upload routes
/// (`POST /media/v1/artifacts`, `POST /media/v1/uploads`, `PATCH /media/v1/uploads/<id>`) take its
/// bytes as they are. Every other route refuses a body that is not UTF-8.
pub fn handle_wire_bytes(
    host: &Resource,
    request: WireRequest<'_>,
    now: u64,
    access: &mut dyn Access,
) -> WireResponse {
    let configured = match Configured::parse(host) {
        Ok(configured) => configured,
        Err(denied) => return denied_response(None, denied).into(),
    };
    handle_configured_wire(&configured, request, now, access, Mode::ProtectedResource)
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
    use serde_json::json;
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

    fn seat_with(
        issuer: &str,
        subject: &str,
        scope: &str,
        key: Option<OwnKey>,
        place: Option<&str>,
    ) -> Seat {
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
    }

    pub(super) struct SpyAccess {
        resolver: Option<std::sync::Arc<dyn MediaResolver>>,
        lookups: usize,
        seat_calls: usize,
        lookup_args: Vec<(String, String)>,
        seat_args: Vec<(String, String, String)>,
        token: Option<Token>,
        seat: Option<Seat>,
    }

    impl SpyAccess {
        fn with_token_and_seat(token: Option<Token>, seat: Option<Seat>) -> Self {
            Self {
                resolver: None,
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
        fn media_resolver(&self) -> Option<std::sync::Arc<dyn MediaResolver>> {
            self.resolver.clone()
        }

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
        let mut spy = SpyAccess::with_token_and_seat(None, None);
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
        let mut spy = SpyAccess::with_token_and_seat(None, None);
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

        let list_with_token = json!({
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
        .to_string();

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
                list_with_token.clone(),
            ),
            (
                "body access_token with header",
                "/mcp",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Authorization", &auth),
                ],
                list_with_token,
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

        // A length that is not the body's own, or no plain number, is refused before anybody is looked up.
        let right = list.len().to_string();
        let doubled = format!("{right}, {right}");
        for length in ["", "1", &format!("+{right}"), &doubled, &right] {
            let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), None);
            let headers = [
                ("Host", "mcp.example.test"),
                ("Content-Type", "application/json"),
                ("Authorization", &*auth),
                ("Content-Length", length),
            ];
            let request = Request {
                method: "POST",
                target: "/mcp",
                headers: &headers,
                body: &list,
            };
            let status = handle(&host, request, NOW, &mut spy).status;
            let looked_up = length == right;
            assert_eq!((status == 400, spy.lookups > 0), (!looked_up, looked_up));
        }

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

    // A bad-subject token must not reach a seat and call the door under its key.
    #[test]
    fn a_token_with_an_empty_or_control_subject_never_reaches_its_seat() {
        let host = resource();
        let secret = "opaque-bad-subject-token-31";
        let auth = format!("Bearer {secret}");
        let notice = json!({
            "jsonrpc": "2.0",
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        for subject in ["", "a\u{1}b"] {
            let token = Token {
                subject: subject.into(),
                ..valid_token(&host)
            };
            let seat = Seat {
                issuer: host.issuer.clone(),
                subject: subject.into(),
                scope: host.scope.clone(),
                server: Server {
                    door: PathBuf::from("/nonexistent-door-never-touched"),
                    key: Some(make_key("bad-subject")),
                    folder: None,
                    place: Some(r#"{"world":"home"}"#.into()),
                    forms: Forms::walked(&[]),
                },
                replies: Replies::new(0),
            };
            let mut spy = SpyAccess::with_token_and_seat(Some(token), Some(seat));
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
                    body: &notice,
                },
                NOW,
                &mut spy,
            );
            assert_eq!(resp.status, 401, "subject {subject:?}: {}", resp.body);
            assert_eq!((spy.lookups, spy.seat_calls), (1, 0), "subject {subject:?}");
            assert_no_bearer_leak(&resp, secret);
        }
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
        let unkeyed = seat_with(&host.issuer, "alice", &host.scope, None, None);
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(unkeyed));
        let resp = handle(&host, post, NOW, &mut spy);
        assert_eq!(resp.status, 403);
        assert_eq!((spy.lookups, spy.seat_calls), (1, 1));
        assert_no_bearer_leak(&resp, secret);

        // Seat has a key, but its subject disagrees with the verified token -> fail closed.
        let wrong_subject = seat_with(
            &host.issuer,
            "bob",
            &host.scope,
            Some(make_key("wrong-sub")),
            None,
        );
        let mut spy = SpyAccess::with_token_and_seat(Some(valid_token(&host)), Some(wrong_subject));
        let resp = handle(&host, post, NOW, &mut spy);
        assert_eq!(resp.status, 403);
        assert_eq!((spy.lookups, spy.seat_calls), (1, 1));
        assert_no_bearer_leak(&resp, secret);

        // Client names another place in tools/call: a non-object place is refused at once; another object place is
        // let through only where the Gate says the seat's key holds a grant, and this door never answers -> 403.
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

    #[test]
    fn limits_read_unset_as_default_caps_owner_numbers_as_caps_and_fail_closed_on_invalid() {
        // B16 (good defaults, 28 Dec 2026): byte caps left out of the map are the engine's defaults,
        // 64 KiB of head and 32 MiB of body; the time limit left out stays unset (5 s when serving).
        let unset = json!({
            "key": "talk.lead.defaults",
            "value": {"Map": {"mcp": {"Map": {"poll_ms": {"Int": 5000}}}}}
        });
        let limits = Limits::from_lead_defaults(&unset).unwrap();
        assert_eq!(limits.header_bytes(), Some(DEFAULT_HTTP_HEADER_BYTES));
        assert_eq!(limits.body_bytes(), Some(DEFAULT_HTTP_BODY_BYTES));
        assert_eq!(
            (DEFAULT_HTTP_HEADER_BYTES, DEFAULT_HTTP_BODY_BYTES),
            (65_536, 33_554_432)
        );
        assert_eq!(limits.io_ms(), None);
        assert_eq!(limits.io_timeout(), None);

        // The talk pack's own default map names the same caps (pack-talk's lead_defaults test).
        let shipped = json!({"Map": {"mcp": {"Map": {
            "poll_ms": {"Int": 5000},
            "http_header_bytes": {"Int": 65_536},
            "http_body_bytes": {"Int": 33_554_432}
        }}}});
        let shipped = Limits::from_lead_defaults(&shipped).unwrap();
        assert_eq!(shipped.header_bytes(), Some(DEFAULT_HTTP_HEADER_BYTES));
        assert_eq!(shipped.body_bytes(), Some(DEFAULT_HTTP_BODY_BYTES));

        // Explicit "Absent" values are the Owner's "no cap": unbounded.
        let explicit_absent = json!({
            "Map": {
                "mcp": {
                    "Map": {
                        "poll_ms": {"Int": 5000},
                        "http_header_bytes": "Absent",
                        "http_body_bytes": "Absent",
                        "http_io_ms": "Absent"
                    }
                }
            }
        });
        assert_eq!(
            Limits::from_lead_defaults(&explicit_absent).unwrap(),
            Limits::unbounded()
        );

        // Owner sets any subset or all three positive numbers -> enforced.
        let set_all = json!({
            "key": "talk.lead.defaults",
            "value": {
                "Map": {
                    "mcp": {
                        "Map": {
                            "poll_ms": {"Int": 5000},
                            "http_header_bytes": {"Int": 512},
                            "http_body_bytes": {"Int": 400},
                            "http_io_ms": {"Int": 250}
                        }
                    }
                }
            }
        });
        let tight = Limits::from_lead_defaults(&set_all).unwrap();
        assert_eq!(tight.header_bytes(), Some(512));
        assert_eq!(tight.body_bytes(), Some(400));
        assert_eq!(tight.io_ms(), Some(250));
        assert_eq!(
            tight.io_timeout(),
            Some(std::time::Duration::from_millis(250))
        );

        // Missing mcp group, wrong key, zero/negative Int, or wrong value type fail closed.
        for bad in [
            json!({"Map": {}}),
            json!({"key": "other.key", "value": {"Map": {"mcp": {"Map": {}}}}}),
            json!({"Map": {"mcp": {"Map": {"http_header_bytes": {"Int": 0}}}}}),
            json!({"Map": {"mcp": {"Map": {"http_body_bytes": {"Int": -5}}}}}),
            json!({"Map": {"mcp": {"Map": {"http_io_ms": {"Text": "100"}}}}}),
        ] {
            assert!(Limits::from_lead_defaults(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn loopback_server_validates_host_supplied_listener_and_resource_strictly() {
        use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let bound = listener.local_addr().unwrap();
        let good_resource = |addr: SocketAddr| Resource {
            endpoint: format!("http://{addr}/mcp"),
            metadata_url: format!("http://{addr}/.well-known/oauth-protected-resource"),
            origins: vec!["https://client.example.test".into()],
            issuer: "https://issuer.example.test".into(),
            scope: "notes.read".into(),
        };

        // Non-loopback configured IP -> refused.
        assert!(
            LoopbackServer::new(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), bound.port()),
                listener.try_clone().unwrap(),
                good_resource(bound),
            )
            .is_err()
        );

        // Port 0 configured -> refused.
        assert!(
            LoopbackServer::new(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                listener.try_clone().unwrap(),
                good_resource(bound),
            )
            .is_err()
        );

        // Listener bound to a different port -> refused.
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        assert!(LoopbackServer::new(bound, other, good_resource(bound)).is_err());

        // Wildcard-bound listener -> refused even if configured address claims loopback.
        if let Ok(wild) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)) {
            let wp = wild.local_addr().unwrap().port();
            let lo = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), wp);
            assert!(LoopbackServer::new(lo, wild, good_resource(lo)).is_err());
        }

        // Wildcard origin "*" in Resource -> refused at startup.
        let mut wild_origin = good_resource(bound);
        wild_origin.origins = vec!["*".into()];
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), wild_origin).is_err());

        // Non-standard metadata_url path -> refused at startup.
        let mut bad_meta = good_resource(bound);
        bad_meta.metadata_url = format!("http://{bound}/custom-metadata");
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), bad_meta).is_err());

        // Non-matching endpoint host -> refused at startup.
        let mut wrong_host = good_resource(bound);
        wrong_host.endpoint = format!("http://127.0.0.2:{}/mcp", bound.port());
        wrong_host.metadata_url = format!(
            "http://127.0.0.2:{}/.well-known/oauth-protected-resource",
            bound.port()
        );
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), wrong_host).is_err());

        // Empty or multi-listener Vec -> refused.
        assert!(LoopbackServer::from_listeners(bound, vec![], good_resource(bound)).is_err());
        assert!(
            LoopbackServer::from_listeners(
                bound,
                vec![listener.try_clone().unwrap(), listener.try_clone().unwrap()],
                good_resource(bound),
            )
            .is_err()
        );

        // Path-suffixed RFC 9728 metadata_url (/.well-known/oauth-protected-resource/mcp) succeeds.
        let mut suffixed = good_resource(bound);
        suffixed.metadata_url = format!("http://{bound}/.well-known/oauth-protected-resource/mcp");
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), suffixed).is_ok());

        // Standard root metadata_url with localhost:<port> also succeeds.
        let mut localhost = good_resource(bound);
        localhost.endpoint = format!("http://localhost:{}/mcp", bound.port());
        localhost.metadata_url = format!(
            "http://localhost:{}/.well-known/oauth-protected-resource",
            bound.port()
        );
        assert!(LoopbackServer::new(bound, listener, localhost).is_ok());
    }

    #[test]
    fn wire_framing_and_value_encoding_and_param_declarations_enforce_http_rules() {
        use access::Denied;
        use post::{BodyFraming, parse_wire_head};
        use routes::{McpParamHeader, decode_header_value, validate_params_against_schema};

        // Strict wire head checks (with explicit body cap and with None = unbounded).
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.0\r\nHost: 127.0.0.1:9\r\nContent-Length: 2\r\n\r\n",
                Some(1024),
            )
            .unwrap_err(),
            Denied::HttpVersionNotSupported
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\n\r\n",
                Some(1024),
            )
            .unwrap_err(),
            Denied::LengthRequired
        );
        let (method, target, headers, framing) = parse_wire_head(
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: chunked\r\n\r\n",
            Some(1024),
        )
        .unwrap();
        assert_eq!((method.as_str(), target.as_str()), ("POST", "/mcp"));
        assert_eq!(framing, BodyFraming::Chunked);
        assert!(
            !headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
        );
        let (_, _, upper_headers, upper_framing) = parse_wire_head(
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: \t CHUNKED \r\n\r\n",
            Some(1024),
        )
        .unwrap();
        assert_eq!(upper_framing, BodyFraming::Chunked);
        assert!(
            !upper_headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
        );
        for unsupported in [
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: gzip, chunked\r\n\r\n"
                .as_slice(),
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: gzip\r\n\r\n",
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: chunked, chunked\r\n\r\n",
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: deflate\r\n\r\n",
            b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: \r\n\r\n",
        ] {
            assert_eq!(
                parse_wire_head(unsupported, Some(1024)).unwrap_err(),
                Denied::NotImplemented
            );
        }
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n",
                Some(1024),
            )
            .unwrap_err(),
            Denied::BadRequest
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n",
                Some(1024),
            )
            .unwrap_err(),
            Denied::BadRequest
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 2\r\nTransfer-Encoding: gzip\r\n\r\n",
                Some(1024),
            )
            .unwrap_err(),
            Denied::BadRequest
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 2048\r\n\r\n",
                Some(1024),
            )
            .unwrap_err(),
            Denied::PayloadTooLarge
        );
        // Same 2048-byte Content-Length succeeds when body_bytes limit is unset (None).
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 2048\r\n\r\n",
                None,
            )
            .unwrap()
            .3,
            BodyFraming::Fixed(2048)
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost : 127.0.0.1:9\r\nContent-Length: 2\r\n\r\n",
                None,
            )
            .unwrap_err(),
            Denied::BadRequest
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\n obs-fold\r\nContent-Length: 2\r\n\r\n",
                None,
            )
            .unwrap_err(),
            Denied::BadRequest
        );
        assert_eq!(
            parse_wire_head(
                b"POST http://127.0.0.1:9/mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 2\r\n\r\n",
                None,
            )
            .unwrap_err(),
            Denied::BadRequest
        );
        assert_eq!(
            parse_wire_head(
                b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:9\r\nExpect: 100-continue\r\nContent-Length: 2\r\n\r\n",
                None,
            )
            .unwrap_err(),
            Denied::ExpectationFailed
        );

        // Streamable HTTP Value Encoding (RFC 4648 padded UTF-8 base64 and plain ASCII).
        assert_eq!(decode_header_value("notes.find").unwrap(), "notes.find");
        assert_eq!(decode_header_value("=?base64?w6k=?=").unwrap(), "é");
        assert_eq!(
            decode_header_value("=?base64?SGVsbG8sIOS4lueVjA==?=").unwrap(),
            "Hello, 世界"
        );
        assert_eq!(
            decode_header_value("=?base64?IHBhZGRlZCA=?=").unwrap(),
            " padded "
        );
        assert_eq!(
            decode_header_value("=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?=").unwrap(),
            "=?base64?literal?="
        );
        for bad_encoded in [
            "=?base64?w6k=",
            "=?base64?w6k?=",
            "=?base64?w6l=?=",
            "=?base64?//8=?=",
            "=?base64?YQFj?=",
            "a\tb",
            "héllo",
        ] {
            assert_eq!(
                decode_header_value(bad_encoded).unwrap_err(),
                Denied::BadRequest,
                "{bad_encoded:?}"
            );
        }

        // Declared x-mcp-header validation (string, integer, boolean) vs mismatch / undeclared.
        let schema = json!({
            "type": "object",
            "properties": {
                "region": {"type": "string", "x-mcp-header": "Zone"},
                "rev": {"type": "integer", "x-mcp-header": "Revision"},
                "fast": {"type": "boolean", "x-mcp-header": "Fast"},
                "plain": {"type": "string"}
            }
        });
        let args = json!({"region": "Hello, 世界", "rev": -42, "fast": true, "plain": "x"})
            .as_object()
            .unwrap()
            .clone();
        let ok_headers = vec![
            McpParamHeader {
                alias_lower: "zone".into(),
                raw: "=?base64?SGVsbG8sIOS4lueVjA==?=",
                decoded: "Hello, 世界".into(),
            },
            McpParamHeader {
                alias_lower: "revision".into(),
                raw: "-42",
                decoded: "-42".into(),
            },
            McpParamHeader {
                alias_lower: "fast".into(),
                raw: "true",
                decoded: "true".into(),
            },
        ];
        assert!(validate_params_against_schema(&schema, &args, &ok_headers).is_ok());

        for bad in [
            vec![McpParamHeader {
                alias_lower: "revision".into(),
                raw: "-43",
                decoded: "-43".into(),
            }],
            vec![McpParamHeader {
                alias_lower: "revision".into(),
                raw: "-042",
                decoded: "-042".into(),
            }],
            vec![McpParamHeader {
                alias_lower: "plain".into(),
                raw: "x",
                decoded: "x".into(),
            }],
        ] {
            assert_eq!(
                validate_params_against_schema(&schema, &args, &bad).unwrap_err(),
                Denied::BadRequest
            );
        }
    }

    #[test]
    fn http_discover_advertises_served_revisions_and_checks_routing_headers() {
        let host = resource();
        let mut spy = SpyAccess::with_token_and_seat(None, None);
        let discover = discover_body();

        let ok = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Accept", "application/json, text/event-stream"),
                    ("MCP-Protocol-Version", "2026-07-28"),
                    ("Mcp-Method", "server/discover"),
                ],
                body: &discover,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(ok.status, 200, "{}", ok.body);
        let body: Value = serde_json::from_str(&ok.body).unwrap();
        let expected_versions: Vec<&str> = std::iter::once("2026-07-28")
            .chain(crate::PROTOCOL_VERSIONS.iter().copied())
            .collect();
        assert_eq!(
            body["result"]["supportedVersions"],
            json!(expected_versions)
        );
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));

        // Unsupported version inside July _meta with matching MCP-Protocol-Version header ->
        // 400 + -32022 advertising all served revisions.
        let bad_ver_body = json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "server/discover",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let bad_ver = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", "2025-11-25"),
                    ("Mcp-Method", "server/discover"),
                ],
                body: &bad_ver_body,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(bad_ver.status, 400, "{}", bad_ver.body);
        let parsed: Value = serde_json::from_str(&bad_ver.body).unwrap();
        assert_eq!(parsed["error"]["code"], -32022);
        assert_eq!(
            parsed["error"]["data"]["supported"],
            json!(expected_versions)
        );

        // Unsigned old-style initialize is refused 401 with zero lookups.
        let init_body = json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "legacy-client", "version": "1"}
            }
        })
        .to_string();
        let anon_init = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                ],
                body: &init_body,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(anon_init.status, 401, "{}", anon_init.body);

        // Inconsistent Mcp-Method, stray Mcp-Name, Mcp-Session-Id, Last-Event-ID, SSE-only Accept.
        for (label, hdrs, expected_status) in [
            (
                "inconsistent Mcp-Method",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Mcp-Method", "tools/list"),
                ],
                400,
            ),
            (
                "stray Mcp-Name on discover",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Mcp-Name", "notes.find"),
                ],
                400,
            ),
            (
                "inconsistent MCP-Protocol-Version",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("MCP-Protocol-Version", "2025-11-25"),
                ],
                400,
            ),
            (
                "Mcp-Session-Id rejected",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", "sess-1"),
                ],
                400,
            ),
            (
                "Last-Event-ID rejected",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Last-Event-ID", "42"),
                ],
                400,
            ),
            (
                "SSE-only Accept rejected",
                vec![
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Accept", "text/event-stream"),
                ],
                406,
            ),
        ] {
            let resp = handle(
                &host,
                Request {
                    method: "POST",
                    target: "/mcp",
                    headers: &hdrs,
                    body: &discover,
                },
                NOW,
                &mut spy,
            );
            assert_eq!(resp.status, expected_status, "{label}: {}", resp.body);
        }
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
    }

    // One of several required scopes must not admit a token by itself.
    #[test]
    fn a_token_with_only_one_of_the_required_scopes_is_not_admitted() {
        let mut host = resource();
        host.scope = "notes.read notes.write".into();
        let auth = "Bearer opaque-token".to_string();
        let list = tools_list_body();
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
        for granted in [
            vec!["notes.read".to_string()],
            vec!["notes.write".to_string()],
        ] {
            let token = Token {
                scopes: granted.clone(),
                ..valid_token(&host)
            };
            let mut spy = SpyAccess::with_token_and_seat(Some(token), None);
            let resp = handle(&host, post, NOW, &mut spy);
            assert_eq!(
                resp.status, 403,
                "only {granted:?} of {}: {}",
                host.scope, resp.body
            );
            assert_eq!(
                (spy.lookups, spy.seat_calls),
                (1, 0),
                "only {granted:?} reached a seat"
            );
        }
        let both = vec!["notes.read".to_string(), "notes.write".to_string()];
        let token = Token {
            scopes: both.clone(),
            ..valid_token(&host)
        };
        let mut spy = SpyAccess::with_token_and_seat(Some(token), None);
        let resp = handle(&host, post, NOW, &mut spy);
        assert_eq!(
            spy.seat_calls, 1,
            "every required scope reaches the seat lookup: {}",
            resp.body
        );
    }

    #[test]
    fn chunked_body_decoder_enforces_rfc9112_framing_bounds_and_splits() {
        use access::Denied;
        use post::{WireOutcome, decode_chunked_body, parse_chunk_size_line};

        let decode_with_step = |leftover: &[u8],
                                tail: &[u8],
                                max: Option<usize>,
                                step: usize|
         -> Result<Vec<u8>, WireOutcome> {
            let mut offset = 0usize;
            decode_chunked_body(leftover, max, |dst| {
                if offset >= tail.len() {
                    return Ok(0);
                }
                let take = (tail.len() - offset).min(step).min(dst.len());
                dst[..take].copy_from_slice(&tail[offset..offset + take]);
                offset += take;
                Ok(take)
            })
        };

        // Empty body (including leading-zero last-chunk and valid chunk extension).
        for empty in [b"0\r\n\r\n".as_slice(), b"000\r\n\r\n", b"0;end=1\r\n\r\n"] {
            assert_eq!(decode_with_step(empty, b"", Some(16), 1).unwrap(), b"");
        }

        // Single-chunk, multi-chunk with extensions, and multi-byte UTF-8 split across chunks.
        // "caf\u{00e9} \u{4e16}\u{754c}" -> b"caf\xc3\xa9 \xe4\xb8\x96\xe7\x95\x8c"
        let utf8_wire: Vec<u8> = [
            b"4;ext=1\r\ncaf\xc3\r\n".as_slice(),
            b"4;a=\"b\\\"c\";flag\r\n\xa9 \xe4\xb8\r\n",
            b"4;k = \"v;1\"\r\n\x96\xe7\x95\x8c\r\n",
            b"0\r\n\r\n",
        ]
        .concat();
        let expected = "café 世界".as_bytes();
        // Every leftover split boundary + 1-byte streaming reads across every chunk boundary.
        for split in 0..=utf8_wire.len() {
            let decoded = decode_with_step(
                &utf8_wire[..split],
                &utf8_wire[split..],
                Some(expected.len()),
                1,
            )
            .unwrap();
            assert_eq!(decoded, expected, "split={split}");
        }
        for step in [2, 3, 7, 64] {
            let decoded = decode_with_step(b"", &utf8_wire, Some(expected.len()), step).unwrap();
            assert_eq!(decoded, expected, "step={step}");
        }

        // Body-size cap enforced BEFORE reading or allocating chunk payload bytes.
        let mut fill_calls = 0usize;
        let single_over = decode_chunked_body(b"11\r\n", Some(16), |_| {
            fill_calls += 1;
            Ok(0)
        });
        assert_eq!(
            single_over,
            Err(WireOutcome::Error(Denied::PayloadTooLarge))
        );
        assert_eq!(
            fill_calls, 0,
            "oversized single chunk must reject before reading payload bytes"
        );

        let mut fill_calls = 0usize;
        let cumulative_over = decode_chunked_body(b"a\r\n0123456789\r\n7\r\n", Some(16), |_| {
            fill_calls += 1;
            Ok(0)
        });
        assert_eq!(
            cumulative_over,
            Err(WireOutcome::Error(Denied::PayloadTooLarge))
        );
        assert_eq!(
            fill_calls, 0,
            "cumulative oversized chunk must reject before reading second chunk payload"
        );

        // Overflowing checked_add (1 + usize::MAX) rejects immediately even when unbounded.
        assert_eq!(
            decode_with_step(b"1\r\na\r\nffffffffffffffff\r\n", b"", None, 1),
            Err(WireOutcome::Error(Denied::PayloadTooLarge))
        );

        // Non-empty trailer lines after `0\r\n` MUST return 400 Bad Request.
        for trailer in [
            b"0\r\nX-Trailer: 1\r\n\r\n".as_slice(),
            b"0\r\nX",
            b"0\r\n\n",
            b"0\r\n\rX",
        ] {
            assert_eq!(
                decode_with_step(trailer, b"", Some(64), 1),
                Err(WireOutcome::Error(Denied::BadRequest)),
                "trailer={trailer:?}"
            );
        }

        // Strict chunk-size line syntax checks (RFC 9112 §7.1 / §7.1.1).
        for bad_line in [
            b"".as_slice(),
            b"zz",
            b"-1",
            b"+1",
            b"0x1",
            b" 1",
            b"\t1",
            b"1 ",
            b"1\t",
            b"1 ;ext=1",
            b"1;ext=1 ",
            b"1;ext ",
            b"1;a=1 ;b=2",
            b"1;",
            b"1;;a=1",
            b"1;a=",
            b"1;a=\"unclosed",
            b"1;a=\"bad\x01\"",
            b"1;a=\"bad\x7f\"",
            b"1;a=\"bad\\\x01\"",
            b"1;a=b=c",
            b"1;a=\"x\"extra",
            b"fffffffffffffffff",
        ] {
            assert_eq!(
                parse_chunk_size_line(bad_line),
                Err(Denied::BadRequest),
                "bad_line={bad_line:?}"
            );
        }

        // Overlong chunk-size line (>128 bytes), bare LF/CR, NUL, bad chunk CRLF, truncated EOF.
        let overlong_line = format!("{}\r\n", "0".repeat(129));
        let overlong_unterminated = "a".repeat(200);
        for bad_wire in [
            overlong_line.as_bytes(),
            overlong_unterminated.as_bytes(),
            b"1\na\r\n0\r\n\r\n",
            b"1\ra\r\n0\r\n\r\n",
            b"1\0\r\na\r\n0\r\n\r\n",
            b"1\r\na\n0\r\n\r\n",
            b"1\r\na\r0\r\n\r\n",
            b"1\r\naXX0\r\n\r\n",
            b"",
            b"1",
            b"1\r",
            b"5\r\nhel",
            b"5\r\nhello",
            b"5\r\nhello\r",
            b"0\r\n",
            b"0\r\n\r",
        ] {
            assert_eq!(
                decode_with_step(b"", bad_wire, Some(64), 1),
                Err(WireOutcome::Error(Denied::BadRequest)),
                "bad_wire={bad_wire:?}"
            );
        }

        // Read timeout (408) and server stop (Closed) propagate cleanly across chunk reads.
        assert_eq!(
            decode_chunked_body(b"5\r\nhe", Some(64), |_| {
                Err(WireOutcome::Error(Denied::RequestTimeout))
            }),
            Err(WireOutcome::Error(Denied::RequestTimeout))
        );
        assert_eq!(
            decode_chunked_body(b"5\r\nhe", Some(64), |_| Err(WireOutcome::Closed)),
            Err(WireOutcome::Closed)
        );

        // Direct `http::handle` (via untouched `routes.rs`) still rejects raw `Transfer-Encoding`.
        let host = resource();
        let discover = discover_body();
        let mut spy = SpyAccess::with_token_and_seat(None, None);
        let te_only = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Transfer-Encoding", "chunked"),
                ],
                body: &discover,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(te_only.status, 501, "{}", te_only.body);
        let len = discover.len().to_string();
        let te_and_cl = handle(
            &host,
            Request {
                method: "POST",
                target: "/mcp",
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Content-Type", "application/json"),
                    ("Transfer-Encoding", "chunked"),
                    ("Content-Length", &len),
                ],
                body: &discover,
            },
            NOW,
            &mut spy,
        );
        assert_eq!(te_and_cl.status, 400, "{}", te_and_cl.body);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
    }

    #[test]
    fn path_scoped_and_root_prm_both_serve_identical_metadata_and_enforce_host_and_method() {
        let mut scoped_host = resource();
        scoped_host.metadata_url =
            "https://mcp.example.test/.well-known/oauth-protected-resource/mcp".into();
        let root_meta_host = resource();

        for host in [&scoped_host, &root_meta_host] {
            let mut spy = SpyAccess::with_token_and_seat(None, None);
            let root = handle(
                host,
                Request {
                    method: "GET",
                    target: "/.well-known/oauth-protected-resource",
                    headers: &[("Host", "mcp.example.test"), ("Accept", "application/json")],
                    body: "",
                },
                NOW,
                &mut spy,
            );
            let scoped = handle(
                host,
                Request {
                    method: "GET",
                    target: "/.well-known/oauth-protected-resource/mcp",
                    headers: &[("Host", "mcp.example.test"), ("Accept", "application/json")],
                    body: "",
                },
                NOW,
                &mut spy,
            );
            assert_eq!(root.status, 200, "{}", root.body);
            assert_eq!(scoped.status, 200, "{}", scoped.body);
            assert_eq!(root.body, scoped.body);
            let parsed: Value = serde_json::from_str(&scoped.body).unwrap();
            assert_eq!(parsed["resource"], host.endpoint);
            assert_eq!(parsed["authorization_servers"], json!([host.issuer]));
            assert_eq!(parsed["bearer_methods_supported"], json!(["header"]));
            assert_eq!(parsed["scopes_supported"], json!(["notes.read"]));

            for meta_path in [
                "/.well-known/oauth-protected-resource",
                "/.well-known/oauth-protected-resource/mcp",
            ] {
                let post_meta = handle(
                    host,
                    Request {
                        method: "POST",
                        target: meta_path,
                        headers: &[("Host", "mcp.example.test")],
                        body: "",
                    },
                    NOW,
                    &mut spy,
                );
                assert_eq!(post_meta.status, 405, "{meta_path}: {}", post_meta.body);
                assert_eq!(header(&post_meta, "Allow"), Some("GET"));

                let query_target = format!("{meta_path}?x=1");
                let query_meta = handle(
                    host,
                    Request {
                        method: "GET",
                        target: &query_target,
                        headers: &[("Host", "mcp.example.test")],
                        body: "",
                    },
                    NOW,
                    &mut spy,
                );
                assert_eq!(query_meta.status, 404, "{query_target}");

                let body_meta = handle(
                    host,
                    Request {
                        method: "GET",
                        target: meta_path,
                        headers: &[("Host", "mcp.example.test")],
                        body: "x",
                    },
                    NOW,
                    &mut spy,
                );
                assert_eq!(body_meta.status, 400, "{meta_path} with body");

                // Exact Host pinning & forwarded-header blindness on both root and path-scoped PRM.
                for bad_headers in [
                    &[
                        ("Host", "mcp.example.test:443"),
                        ("X-Forwarded-Host", "mcp.example.test"),
                        ("X-Forwarded-Proto", "https"),
                    ][..],
                    &[
                        ("Host", "evil.test"),
                        ("X-Forwarded-Host", "mcp.example.test"),
                        ("Forwarded", "host=mcp.example.test;proto=https"),
                    ][..],
                ] {
                    let bad = handle(
                        host,
                        Request {
                            method: "GET",
                            target: meta_path,
                            headers: bad_headers,
                            body: "",
                        },
                        NOW,
                        &mut spy,
                    );
                    assert_eq!(bad.status, 400, "{meta_path} {bad_headers:?}: {}", bad.body);
                }
            }

            let wrong_suffix = handle(
                host,
                Request {
                    method: "GET",
                    target: "/.well-known/oauth-protected-resource/other",
                    headers: &[("Host", "mcp.example.test")],
                    body: "",
                },
                NOW,
                &mut spy,
            );
            assert_eq!(wrong_suffix.status, 404);
            assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
        }

        // When endpoint path is "/", only root PRM matches (not "/.well-known/oauth-protected-resource/").
        let mut root_ep = resource();
        root_ep.endpoint = "https://mcp.example.test/".into();
        let mut spy = SpyAccess::with_token_and_seat(None, None);
        let ok = handle(
            &root_ep,
            Request {
                method: "GET",
                target: "/.well-known/oauth-protected-resource",
                headers: &[("Host", "mcp.example.test")],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(ok.status, 200);
        let trailing = handle(
            &root_ep,
            Request {
                method: "GET",
                target: "/.well-known/oauth-protected-resource/",
                headers: &[("Host", "mcp.example.test")],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(trailing.status, 404);
    }

    #[test]
    fn parse_strict_loopback_admits_public_https_and_keeps_http_loopback_pinned() {
        use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let bound = listener.local_addr().unwrap();
        let https_res = Resource {
            endpoint: "https://mcp.example.test/mcp".into(),
            metadata_url: "https://mcp.example.test/.well-known/oauth-protected-resource/mcp"
                .into(),
            origins: vec!["https://client.example.test".into()],
            issuer: "https://issuer.example.test".into(),
            scope: "mcp".into(),
        };

        // Explicit public https:// endpoint behind loopback listener succeeds.
        assert!(
            LoopbackServer::new(bound, listener.try_clone().unwrap(), https_res.clone()).is_ok()
        );

        // Root https:// endpoint and explicit-port nested https:// endpoint succeed.
        let root_https = Resource {
            endpoint: "https://mcp.example.test/".into(),
            metadata_url: "https://mcp.example.test/.well-known/oauth-protected-resource".into(),
            ..https_res.clone()
        };
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), root_https).is_ok());

        let port_https = Resource {
            endpoint: "https://mcp.example.test:8443/api/mcp".into(),
            metadata_url:
                "https://mcp.example.test:8443/.well-known/oauth-protected-resource/api/mcp".into(),
            ..https_res.clone()
        };
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), port_https).is_ok());

        // Non-loopback http:// remains strictly refused.
        let non_loopback_http = Resource {
            endpoint: "http://mcp.example.test/mcp".into(),
            metadata_url: "http://mcp.example.test/.well-known/oauth-protected-resource/mcp".into(),
            ..https_res.clone()
        };
        assert!(
            LoopbackServer::new(bound, listener.try_clone().unwrap(), non_loopback_http).is_err()
        );

        // Mixed schemes or mismatched authority (including explicit :443 vs omitted) are refused.
        let mixed_scheme = Resource {
            metadata_url: "http://mcp.example.test/.well-known/oauth-protected-resource/mcp".into(),
            ..https_res.clone()
        };
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), mixed_scheme).is_err());

        let port_mismatch = Resource {
            metadata_url: "https://mcp.example.test:443/.well-known/oauth-protected-resource/mcp"
                .into(),
            ..https_res.clone()
        };
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), port_mismatch).is_err());

        // Non-loopback configured addr and port 0 remain refused even with valid https:// Resource.
        assert!(
            LoopbackServer::new(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), bound.port()),
                listener.try_clone().unwrap(),
                https_res.clone(),
            )
            .is_err()
        );
        assert!(
            LoopbackServer::new(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                listener.try_clone().unwrap(),
                https_res.clone(),
            )
            .is_err()
        );

        // /.well-known overlap and wildcard origin remain refused with https://.
        let well_known_ep = Resource {
            endpoint: "https://mcp.example.test/.well-known/x".into(),
            metadata_url: "https://mcp.example.test/.well-known/oauth-protected-resource".into(),
            ..https_res.clone()
        };
        assert!(LoopbackServer::new(bound, listener.try_clone().unwrap(), well_known_ep).is_err());

        let mut wild_origin = https_res;
        wild_origin.origins = vec!["*".into()];
        assert!(LoopbackServer::new(bound, listener, wild_origin).is_err());
    }

    #[test]
    fn media_streams_binary_and_rechecks_the_seat_before_not_modified() {
        let home = proofs_host::program::Home::with(&["artifacts"]);
        let reader = home.person("viewer");
        home.member(&reader);
        let bytes = [0_u8, 255, 128, 10];
        let uploaded = home.owner(
            "artifacts.upload",
            json!({"file": null, "name": "raw.bin", "media_type": "application/octet-stream",
                   "bytes": bytes, "fork_from": null, "made_from": null}),
        );
        let key = proofs_host::seats::key_of(&uploaded["file"]);
        let read = home.owner(
            "artifacts.read",
            json!({"artifact": {"table": "memory.entity", "key": key}, "version": 1,
                   "from": 0, "len": 0, "encoding": "media_ref"}),
        );
        let target = read["media_ref"]["media_path"].as_str().unwrap();
        let etag = read["media_ref"]["etag"].as_str().unwrap();
        let host = resource();
        let token = valid_token(&host);
        let mut seat = seat_with(
            &token.issuer,
            &token.subject,
            &host.scope,
            Some(reader.key()),
            Some(&home.place.to_string()),
        );
        seat.server.door = home.seats.clone();
        struct MediaAccess {
            token: Token,
            seat: Seat,
            consent: bool,
        }
        impl Access for MediaAccess {
            fn lookup(&mut self, _: &str, _: &str) -> Option<Token> {
                Some(self.token.clone())
            }

            fn select_place(&mut self, requested: Option<&Value>) -> bool {
                assert!(requested.is_none());
                self.consent
            }

            fn seat(&mut self, _: &str, _: &str, _: &str) -> Option<&Seat> {
                Some(&self.seat)
            }
        }
        let mut access = MediaAccess {
            token,
            seat,
            consent: true,
        };
        let request = |access: &mut MediaAccess, method: &str, target: &str, validator: &str| {
            handle_wire(
                &host,
                Request {
                    method,
                    target,
                    headers: &[
                        ("Host", "mcp.example.test"),
                        ("Authorization", "Bearer reader"),
                        ("If-None-Match", validator),
                    ],
                    body: "",
                },
                NOW,
                access,
            )
        };
        let get = request(&mut access, "GET", target, "\"other\"");
        assert_eq!(get.status, 200);
        assert_eq!(get.body, ResponseBody::Bytes(bytes.to_vec()));
        assert!(get.headers.iter().any(|(k, v)| k == "ETag" && v == etag));
        let head = request(&mut access, "HEAD", target, "\"other\"");
        assert_eq!(head.status, 200);
        assert!(head.body.is_empty());
        assert!(
            head.headers
                .iter()
                .any(|(k, v)| k == "Content-Length" && v == "4")
        );
        let cached = request(&mut access, "GET", target, etag);
        assert_eq!(cached.status, 304);
        assert!(cached.body.is_empty());
        let wrong = target.replace(&blake3::hash(&bytes).to_hex().to_string(), &"0".repeat(64));
        assert_eq!(request(&mut access, "GET", &wrong, "*").status, 404);
        access.consent = false;
        assert_eq!(request(&mut access, "GET", target, etag).status, 403);
        access.consent = true;
        home.revoke(&reader);
        assert_eq!(request(&mut access, "GET", target, etag).status, 403);
    }

    pub(super) fn media_reader(
        home: &proofs_host::program::Home,
    ) -> (Resource, proofs_host::program::Seat, SpyAccess) {
        let reader = home.person("viewer");
        home.member(&reader);
        let host = resource();
        let token = valid_token(&host);
        let mut seat = seat_with(
            &token.issuer,
            &token.subject,
            &host.scope,
            Some(reader.key()),
            Some(&home.place.to_string()),
        );
        seat.server.door = home.seats.clone();
        (
            host,
            reader,
            SpyAccess::with_token_and_seat(Some(token), Some(seat)),
        )
    }

    pub(super) fn upload_media(
        home: &proofs_host::program::Home,
        name: &str,
        bytes: &[u8],
    ) -> Value {
        home.owner(
            "artifacts.upload",
            json!({"file": null, "name": name, "media_type": "application/octet-stream",
                   "bytes": bytes, "fork_from": null, "made_from": null}),
        )
    }

    #[test]
    fn media_hash_only_rechecks_visibility_before_not_modified() {
        let home = proofs_host::program::Home::with(&["artifacts"]);
        let (host, reader, mut access) = media_reader(&home);
        let bytes = [0, 0xff, 0x80, 1];
        upload_media(&home, "visible.bin", &bytes);
        let target = format!("/media/v1/artifacts/{}", blake3::hash(&bytes).to_hex());
        let mut get = |target: &str, validator: &str| {
            handle_wire(
                &host,
                Request {
                    method: "GET",
                    target,
                    headers: &[
                        ("Host", "mcp.example.test"),
                        ("Authorization", "Bearer reader"),
                        ("If-None-Match", validator),
                    ],
                    body: "",
                },
                NOW,
                &mut access,
            )
        };
        let response = get(&target, "\"other\"");
        assert_eq!(response.status, 200);
        assert_eq!(response.body, ResponseBody::Bytes(bytes.to_vec()));
        let (_, etag) = response.headers.iter().find(|(k, _)| k == "ETag").unwrap();
        let cached = get(&target, etag);
        assert_eq!(cached.status, 304);
        assert!(cached.body.is_empty());
        let absent = format!("/media/v1/artifacts/{}", "0".repeat(64));
        assert_eq!(get(&absent, "*").status, 404);
        home.revoke(&reader);
        assert!(matches!(get(&target, etag).status, 403 | 404));
    }

    #[test]
    fn media_auto_fallback_keeps_safe_headers_and_ignores_stale_webp_validators() {
        struct Fallback;
        impl MediaResolver for Fallback {
            fn resolve(
                &self,
                req: &MediaRequest,
                fetch_source: &mut dyn FnMut() -> Result<Vec<u8>, MediaError>,
            ) -> Result<ResolvedMedia, MediaError> {
                assert_eq!(req.format, MediaFormat::Webp);
                assert!(!req.explicit_format && req.accept_original);
                assert_eq!(req.source_mime, "image/png");
                Ok(ResolvedMedia {
                    bytes: fetch_source()?,
                    content_type: "application/octet-stream".into(),
                    etag: canonical_etag_parts(
                        &req.blob_hash_hex,
                        MediaVariant::Full,
                        MediaFormat::Original,
                        None,
                        None,
                        0,
                    ),
                    format: MediaFormat::Original,
                    cache_hit: false,
                    width: None,
                    height: None,
                })
            }
        }

        let home = proofs_host::program::Home::with(&["artifacts"]);
        let (host, _, mut access) = media_reader(&home);
        access.resolver = Some(std::sync::Arc::new(Fallback));
        for (name, bytes) in [
            ("html.png", b"<html><script>1</script></html>".as_slice()),
            ("svg.png", b"<svg onload='alert(1)'/>".as_slice()),
        ] {
            home.owner(
                "artifacts.upload",
                json!({"file": null, "name": name, "media_type": "image/png",
                       "bytes": bytes, "fork_from": null, "made_from": null}),
            );
            let hex = blake3::hash(bytes).to_hex();
            let stale = format!("\"blake3:{hex}:full:webp:w0:h0:q90\"");
            let response = handle_wire(
                &host,
                Request {
                    method: "GET",
                    target: &format!("/media/v1/artifacts/{hex}?format=auto"),
                    headers: &[
                        ("Host", "mcp.example.test"),
                        ("Authorization", "Bearer reader"),
                        ("Accept", "image/webp, image/png;q=0.8"),
                        ("If-None-Match", &stale),
                    ],
                    body: "",
                },
                NOW,
                &mut access,
            );
            assert_eq!(response.status, 200);
            assert_eq!(response.body.as_bytes(), bytes);
            let header = |name: &str| {
                response
                    .headers
                    .iter()
                    .find(|(k, _)| k == name)
                    .unwrap()
                    .1
                    .as_str()
            };
            assert_eq!(header("Content-Type"), "image/png");
            assert_eq!(header("X-Content-Type-Options"), "nosniff");
            assert_eq!(
                header("Content-Security-Policy"),
                "default-src 'none'; sandbox"
            );
            assert_eq!(header("ETag"), format!("\"blake3:{hex}:full:original\""));
        }
    }

    #[test]
    fn media_route_enforces_auth_method_hash_and_image_accept_without_json_406() {
        let host = resource();
        let hash_hex = "a".repeat(64);
        let mut spy = SpyAccess::with_token_and_seat(None, None);

        // Missing Bearer on GET /media/v1/artifacts/<hash> with image-only Accept -> 401 (never 406!).
        let unauth = handle_wire(
            &host,
            Request {
                method: "GET",
                target: &format!("/media/v1/artifacts/{hash_hex}?variant=thumb&format=auto"),
                headers: &[
                    ("Host", "mcp.example.test"),
                    ("Accept", "image/avif, image/webp"),
                ],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(unauth.status, 401);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));

        // POST is refused with 405 Allow: GET, HEAD.
        let bad_method = handle_wire(
            &host,
            Request {
                method: "POST",
                target: &format!("/media/v1/artifacts/{hash_hex}"),
                headers: &[("Host", "mcp.example.test"), ("Accept", "image/webp")],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(bad_method.status, 405);
        assert!(
            bad_method
                .headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("allow") && v == "GET, HEAD")
        );

        // Malformed hash or query access_token -> 400 Bad Request before touching Access.
        let bad_hash = handle_wire(
            &host,
            Request {
                method: "GET",
                target: "/media/v1/artifacts/not-a-hex-hash",
                headers: &[("Host", "mcp.example.test"), ("Accept", "image/webp")],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(bad_hash.status, 400);

        let query_token = handle_wire(
            &host,
            Request {
                method: "GET",
                target: &format!("/media/v1/artifacts/{hash_hex}?access_token=leaked"),
                headers: &[("Host", "mcp.example.test"), ("Accept", "image/webp")],
                body: "",
            },
            NOW,
            &mut spy,
        );
        assert_eq!(query_token.status, 400);
        assert_eq!((spy.lookups, spy.seat_calls), (0, 0));
    }
}
