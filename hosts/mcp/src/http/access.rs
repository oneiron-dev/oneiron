//! Typed per-request admission for the MCP HTTP protected-resource boundary: canonical host
//! configuration, exact authority and origin validation, fresh opaque-token introspection, and
//! issuer-qualified keyed seat binding. Unverified or unkeyed seats cannot cross this boundary
//! (never implicit-machine `ask_raw`).

use super::media::MediaResolver;
use crate::{HttpContext, KeyedServer, Replies, Server};
use serde_json::Value;
use std::net::{Ipv6Addr, SocketAddr};
use std::sync::Arc;

/// RFC 9728 §3.1 standard well-known prefix for OAuth 2.0 Protected Resource Metadata.
pub(super) const RESOURCE_METADATA_WELL_KNOWN: &str = "/.well-known/oauth-protected-resource";

/// Host-supplied constants for one MCP protected resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    pub endpoint: String,
    pub metadata_url: String,
    pub origins: Vec<String>,
    pub issuer: String,
    pub scope: String,
}

/// Authenticated local introspection outcome for one opaque bearer token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub issuer: String,
    pub subject: String,
    pub audience: String,
    pub scopes: Vec<String>,
    pub expires_at: u64,
    pub active: bool,
    pub revoked: bool,
}

/// Host-supplied signed-in seat bound to `(issuer, subject, scope)` with its own restricted Gate
/// grants, enrolled key, bound place, and reply state.
pub struct Seat {
    pub issuer: String,
    pub subject: String,
    pub scope: String,
    pub server: Server,
    pub replies: Replies,
}

/// Host-supplied local token introspection and issuer-qualified seat resolution.
pub trait Access {
    fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token>;
    /// Intersect the seat with per-bearer consent before ordinary seat/grant checks.
    fn select_place(&mut self, _requested: Option<&Value>) -> bool {
        true
    }
    fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat>;

    /// Optional host-supplied binary media derivative transcoder and content-addressed cache.
    /// Invoked strictly AFTER Bearer verification, seat binding, and live Gate authorization.
    fn media_resolver(&self) -> Option<Arc<dyn MediaResolver>> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn parse(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("http") {
            Some(Self::Http)
        } else if raw.eq_ignore_ascii_case("https") {
            Some(Self::Https)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Authority {
    pub(super) host: String,
    pub(super) port: Option<u16>,
}

impl Authority {
    /// Canonical lowercase `host` or `host:port` serialization of this authority.
    pub(super) fn canonical(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }

    /// Whether this authority explicitly binds the configured loopback address and port (either
    /// the exact loopback IP literal or `localhost`, with matching port).
    pub(super) fn matches_loopback(&self, configured: SocketAddr) -> bool {
        if !configured.ip().is_loopback() || configured.port() == 0 {
            return false;
        }
        let port_ok = match self.port {
            Some(port) => port == configured.port(),
            None => configured.port() == 80,
        };
        if !port_ok {
            return false;
        }
        if self.host == "localhost" {
            return true;
        }
        match configured {
            SocketAddr::V4(v4) => self.host == v4.ip().to_string(),
            SocketAddr::V6(v6) => self
                .host
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<Ipv6Addr>().ok())
                .is_some_and(|ip| ip == *v6.ip()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Origin {
    scheme: Scheme,
    authority: Authority,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CanonicalUrl {
    pub(super) scheme: Scheme,
    pub(super) authority: Authority,
    pub(super) path: String,
}

/// Validated view of a host-supplied [`Resource`].
pub(super) struct Configured<'a> {
    pub(super) raw: &'a Resource,
    pub(super) endpoint: CanonicalUrl,
    pub(super) metadata: CanonicalUrl,
    origins: Vec<Origin>,
}

/// Admission and framing refusal reasons mapped to HTTP responses without reflecting credentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(super) enum Denied {
    BadRequest,
    Unauthorized { invalid_token: bool },
    ForbiddenOrigin,
    InsufficientScope,
    AccessDenied,
    NotFound,
    MethodNotAllowed(&'static str),
    NotAcceptable,
    RequestTimeout,
    Conflict,
    LengthRequired,
    PayloadTooLarge,
    UnsupportedMediaType,
    ExpectationFailed,
    HeadersTooLarge,
    InternalError,
    NotImplemented,
    HttpVersionNotSupported,
}

/// Proof that a bearer token passed fresh local introspection for a validated [`Configured`] host.
/// Never retains the raw bearer credential.
pub(super) struct VerifiedToken {
    subject: String,
    scopes: Vec<String>,
}

/// Proof that a verified token resolved to a matching, enrolled keyed [`Seat`] (never `ask_raw`).
pub(super) struct AdmittedSeat<'a> {
    context: HttpContext,
    server: KeyedServer<'a>,
    replies: &'a Replies,
}

impl<'a> Configured<'a> {
    pub(super) fn parse(host: &'a Resource) -> Result<Self, Denied> {
        let endpoint = parse_url(&host.endpoint, true).ok_or(Denied::BadRequest)?;
        let metadata = parse_url(&host.metadata_url, true).ok_or(Denied::BadRequest)?;
        let _issuer = parse_url(&host.issuer, false).ok_or(Denied::BadRequest)?;
        if !valid_scope(&host.scope) {
            return Err(Denied::BadRequest);
        }
        let origins = host
            .origins
            .iter()
            .filter_map(|origin| parse_origin(origin))
            .collect();
        Ok(Self {
            raw: host,
            endpoint,
            metadata,
            origins,
        })
    }

    /// Strict startup validation for the loopback HTTP POST server:
    /// - `configured` is an explicit loopback IP and non-zero port;
    /// - `endpoint` and `metadata_url` share the same scheme and exact authority, using either
    ///   `http://` bound to the exact configured loopback address/port (or `localhost:<port>`), or
    ///   an explicitly configured public `https://` endpoint behind a loopback proxy/tunnel;
    /// - `endpoint` uses a non-well-known path and `metadata_url` uses the standard RFC 9728
    ///   address (`/.well-known/oauth-protected-resource` or
    ///   `/.well-known/oauth-protected-resource<endpoint_path>`);
    /// - `origins` contains only exact origins (no `*` wildcard, no malformed origin).
    pub(super) fn parse_strict_loopback(
        host: &'a Resource,
        configured: SocketAddr,
    ) -> Result<Self, String> {
        if !configured.ip().is_loopback() || configured.port() == 0 {
            return Err(
                "configured address must be an explicit loopback ip and non-zero port".into(),
            );
        }
        let endpoint =
            parse_url(&host.endpoint, true).ok_or_else(|| "invalid endpoint URL".to_string())?;
        let metadata = parse_url(&host.metadata_url, true)
            .ok_or_else(|| "invalid metadata_url".to_string())?;
        let _issuer =
            parse_url(&host.issuer, false).ok_or_else(|| "invalid issuer URL".to_string())?;
        if !valid_scope(&host.scope) {
            return Err("invalid scope".into());
        }
        if endpoint.scheme != metadata.scheme {
            return Err("metadata_url scheme must match endpoint scheme".into());
        }
        match endpoint.scheme {
            Scheme::Http => {
                if !endpoint.authority.matches_loopback(configured) {
                    return Err(
                        "endpoint authority does not match the configured loopback address".into(),
                    );
                }
            }
            Scheme::Https => {}
        }
        if metadata.authority != endpoint.authority {
            return Err("metadata_url authority must match endpoint authority".into());
        }
        if endpoint.path.starts_with("/.well-known/") || endpoint.path == "/.well-known" {
            return Err("endpoint path must not overlap /.well-known".into());
        }
        let standard_suffixed = format!("{RESOURCE_METADATA_WELL_KNOWN}{}", endpoint.path);
        let standard_meta = metadata.path == RESOURCE_METADATA_WELL_KNOWN
            || (endpoint.path != "/" && metadata.path == standard_suffixed);
        if !standard_meta {
            return Err(format!(
                "metadata_url path must be {RESOURCE_METADATA_WELL_KNOWN} or {standard_suffixed}"
            ));
        }
        let mut origins = Vec::with_capacity(host.origins.len());
        for raw in &host.origins {
            let parsed = parse_origin(raw)
                .ok_or_else(|| format!("invalid or wildcard origin in resource config: {raw:?}"))?;
            origins.push(parsed);
        }
        Ok(Self {
            raw: host,
            endpoint,
            metadata,
            origins,
        })
    }

    pub(super) fn host_matches(&self, route: &CanonicalUrl, raw_host: &str) -> bool {
        parse_authority(trim_ows(raw_host)).is_some_and(|authority| authority == route.authority)
    }

    pub(super) fn origin_allowed(&self, raw_origin: Option<&str>) -> bool {
        match raw_origin {
            None => true,
            Some(raw) => {
                parse_origin(trim_ows(raw)).is_some_and(|origin| self.origins.contains(&origin))
            }
        }
    }
}

/// Run fresh token introspection against the host's trusted issuer, endpoint audience, clock, and
/// required scope profile.
pub(super) fn verify_token(
    host: &Configured<'_>,
    bearer: &str,
    now: u64,
    access: &mut dyn Access,
) -> Result<VerifiedToken, Denied> {
    let invalid = Denied::Unauthorized {
        invalid_token: true,
    };
    let token = access.lookup(&host.raw.issuer, bearer).ok_or(invalid)?;
    let alive = token.active && !token.revoked && token.expires_at > now;
    let bound = token.issuer == host.raw.issuer
        && token.audience == host.raw.endpoint
        && valid_subject(&token.subject);
    if !alive || !bound {
        return Err(invalid);
    }
    if !scope_satisfied(&host.raw.scope, &token.scopes) {
        return Err(Denied::InsufficientScope);
    }
    Ok(VerifiedToken {
        subject: token.subject,
        scopes: token.scopes,
    })
}

/// Resolve and verify an issuer-qualified, scope-matched, keyed [`Seat`]. Fails closed if the seat
/// is missing, mismatched, wider than the resolved token scope, or lacks an enrolled key or bound
/// place.
pub(super) fn bind_seat<'a>(
    host: &Configured<'_>,
    token: &VerifiedToken,
    access: &'a mut dyn Access,
) -> Result<AdmittedSeat<'a>, Denied> {
    let seat = access
        .seat(&host.raw.issuer, &token.subject, &host.raw.scope)
        .ok_or(Denied::AccessDenied)?;
    let matches = seat.issuer == host.raw.issuer
        && seat.subject == token.subject
        && seat.scope == host.raw.scope
        && scope_satisfied(&seat.scope, &token.scopes);
    if !matches {
        return Err(Denied::AccessDenied);
    }
    let server = seat.server.keyed().ok_or(Denied::AccessDenied)?;
    Ok(AdmittedSeat {
        context: HttpContext {
            issuer: seat.issuer.clone(),
            subject: seat.subject.clone(),
            scope: seat.scope.clone(),
        },
        server,
        replies: &seat.replies,
    })
}

impl AdmittedSeat<'_> {
    pub(super) fn check_call(&self, value: &Value, legacy: bool) -> Result<(), Denied> {
        if is_local_helper_call(value) {
            return Err(Denied::AccessDenied);
        }
        // A place other than the seat's bound one goes on only when contained inside the bound place and granted.
        if let Some(requested) = requested_call_place(value, legacy)?
            && !self.server.admits_place(&requested, self.replies)
        {
            return Err(Denied::AccessDenied);
        }
        Ok(())
    }

    pub(super) fn answer_current(&self, line: &str, value: &Value) -> Option<String> {
        self.server
            .answer_current(self.replies, self.context.clone(), line, value)
    }

    pub(super) fn answer_legacy(&self, line: &str, value: &Value) -> Option<String> {
        self.server
            .answer_legacy(self.replies, self.context.clone(), line, value)
    }

    pub(super) fn tool_input_schema(&self, tool_name: &str) -> Result<Option<Value>, Denied> {
        self.server
            .tool_input_schema(self.replies, self.context.clone(), tool_name)
            .map_err(|_| Denied::BadRequest)
    }

    pub(super) fn call_verb(&self, verb: &str, args: Value) -> std::io::Result<Value> {
        self.server.call_verb_raw(self.context.clone(), verb, args)
    }
}

fn is_local_helper_call(value: &Value) -> bool {
    value.get("method").and_then(Value::as_str) == Some("tools/call")
        && value
            .get("params")
            .and_then(|params| params.get("name"))
            .and_then(Value::as_str)
            == Some(host_node::hook::MAP_TOOL)
}

pub(super) fn requested_call_place(value: &Value, legacy: bool) -> Result<Option<Value>, Denied> {
    if value.get("method").and_then(Value::as_str) != Some("tools/call") {
        return Ok(None);
    }
    let Some(args) = value
        .get("params")
        .and_then(|params| params.get("arguments"))
    else {
        return Ok(None);
    };
    match args {
        Value::Object(fields) => Ok(fields.get("place").filter(|v| !v.is_null()).cloned()),
        Value::String(text) if legacy => match super::parse_json_unique(text) {
            Ok(Value::Object(fields)) => Ok(fields.get("place").filter(|v| !v.is_null()).cloned()),
            Ok(_) => Ok(None),
            Err(super::JsonError::DuplicateKey) => Err(Denied::BadRequest),
            Err(super::JsonError::Invalid) => Ok(None),
        },
        _ => Ok(None),
    }
}

pub(super) fn trim_ows(value: &str) -> &str {
    value.trim_matches(|c| c == ' ' || c == '\t')
}

pub(super) fn valid_scope(scope: &str) -> bool {
    !scope.is_empty()
        && scope.trim() == scope
        && !scope.split(' ').any(str::is_empty)
        && scope
            .bytes()
            .all(|b| (b == b' ' || b.is_ascii_graphic()) && !matches!(b, b'"' | b'\\'))
}

fn scope_satisfied(required: &str, granted: &[String]) -> bool {
    granted.iter().any(|scope| scope == required)
        || (required.contains(' ')
            && required
                .split_ascii_whitespace()
                .all(|part| granted.iter().any(|scope| scope == part)))
}

pub(super) fn valid_subject(subject: &str) -> bool {
    !subject.is_empty()
        && subject.trim() == subject
        && !subject.bytes().any(|b| b.is_ascii_control())
}

fn has_forbidden_uri_char(text: &str) -> bool {
    text.bytes().any(|b| {
        !b.is_ascii_graphic() || matches!(b, b'?' | b'#' | b'@' | b'\\' | b'*' | b'"' | b'\'')
    })
}

pub(super) fn parse_url(raw: &str, default_root: bool) -> Option<CanonicalUrl> {
    if raw.is_empty() || has_forbidden_uri_char(raw) {
        return None;
    }
    let (scheme_raw, rest) = raw.split_once("://")?;
    let scheme = Scheme::parse(scheme_raw)?;
    let (auth_raw, path) = match rest.split_once('/') {
        Some((auth, tail)) => (auth, format!("/{tail}")),
        None if default_root => (rest, "/".to_string()),
        None => (rest, String::new()),
    };
    if path.split('/').any(|seg| matches!(seg, "." | "..")) {
        return None;
    }
    let authority = parse_authority(auth_raw)?;
    Some(CanonicalUrl {
        scheme,
        authority,
        path,
    })
}

pub(super) fn parse_origin(raw: &str) -> Option<Origin> {
    if raw.is_empty() || has_forbidden_uri_char(raw) {
        return None;
    }
    let (scheme_raw, rest) = raw.split_once("://")?;
    if rest.contains('/') {
        return None;
    }
    let scheme = Scheme::parse(scheme_raw)?;
    let authority = parse_authority(rest)?;
    Some(Origin { scheme, authority })
}

fn parse_authority(raw: &str) -> Option<Authority> {
    if raw.is_empty() || has_forbidden_uri_char(raw) || raw.contains('/') || raw.contains(',') {
        return None;
    }
    if let Some(rest) = raw.strip_prefix('[') {
        let (addr_raw, after) = rest.split_once(']')?;
        addr_raw.parse::<Ipv6Addr>().ok()?;
        let port = match after {
            "" => None,
            port_raw => Some(parse_port(port_raw.strip_prefix(':')?)?),
        };
        return Some(Authority {
            host: format!("[{}]", addr_raw.to_ascii_lowercase()),
            port,
        });
    }
    let (host_raw, port) = match raw.split_once(':') {
        Some((host, port_raw)) => (host, Some(parse_port(port_raw)?)),
        None => (raw, None),
    };
    if !valid_hostname(host_raw) {
        return None;
    }
    Some(Authority {
        host: host_raw.to_ascii_lowercase(),
        port,
    })
}

fn parse_port(raw: &str) -> Option<u16> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes[0] == b'0' || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    raw.parse::<u16>().ok().filter(|port| *port > 0)
}

fn valid_hostname(host: &str) -> bool {
    !host.is_empty()
        && host.split('.').all(|label| {
            let bytes = label.as_bytes();
            !bytes.is_empty()
                && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
                && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        })
}
