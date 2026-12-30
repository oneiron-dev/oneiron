//! Strict HTTP/1.1 loopback wire framing, URL/authority parsing, form-urlencoded parsing,
//! and HTML escaping for the host-kept OAuth 2.1 Authorization Server.

use crate::http::{Request, Response};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv6Addr, Shutdown, TcpStream};
use std::time::{Duration, Instant};
use zeroize::Zeroize;

/// Maximum raw HTTP header block bytes admitted on loopback OAuth requests (16 KiB).
pub const MAX_OAUTH_HEADER_BYTES: usize = 16 * 1024;
/// Maximum HTTP request body bytes admitted on loopback OAuth requests (64 KiB).
pub const MAX_OAUTH_BODY_BYTES: usize = 64 * 1024;
/// Default read/write I/O deadline for loopback OAuth HTTP connections.
pub const DEFAULT_OAUTH_IO_TIMEOUT: Duration = Duration::from_secs(5);

const READ_CHUNK_BYTES: usize = 4_096;
const MAX_CHUNK_LINE_BYTES: usize = 128;
const MAX_URI_BYTES: usize = 2_048;

/// Canonical lowercase authority (`host` or `host:port`) used for exact `Host:` pinning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authority {
    pub host: String,
    pub port: Option<u16>,
}

impl Authority {
    pub fn canonical(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }
}

/// Validated canonical `https://` public issuer URL (no trailing slash, no query/fragment/userinfo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicIssuer {
    pub raw: String,
    pub authority: Authority,
    pub path: String,
}

impl PublicIssuer {
    /// Parse and strictly validate `--public-issuer <https-url>`.
    pub fn parse(raw: &str) -> io::Result<Self> {
        if raw.is_empty() || raw.len() > MAX_URI_BYTES || has_forbidden_uri_char(raw) {
            return Err(invalid_input(
                "public_issuer must be a clean https:// URL without query, fragment, or userinfo",
            ));
        }
        let Some(rest) = raw.strip_prefix("https://") else {
            return Err(invalid_input("public_issuer must use the https:// scheme"));
        };
        let (auth_raw, path) = match rest.split_once('/') {
            Some((auth, tail)) => (auth, format!("/{tail}")),
            None => (rest, String::new()),
        };
        if !path.is_empty() {
            if path.ends_with('/') {
                return Err(invalid_input(
                    "public_issuer must not end with a trailing '/'",
                ));
            }
            if path.contains("//") || path.split('/').any(|seg| matches!(seg, "." | "..")) {
                return Err(invalid_input(
                    "public_issuer path must not contain empty or dot segments",
                ));
            }
            if path == "/.well-known" || path.starts_with("/.well-known/") {
                return Err(invalid_input(
                    "public_issuer path must not overlap /.well-known",
                ));
            }
        }
        let authority = parse_authority(auth_raw)
            .ok_or_else(|| invalid_input("public_issuer has an invalid host authority"))?;
        if auth_raw != authority.canonical() {
            return Err(invalid_input(
                "public_issuer host must be canonical lowercase without redundant formatting",
            ));
        }
        Ok(Self {
            raw: raw.to_string(),
            authority,
            path,
        })
    }

    pub fn host_matches(&self, raw_host: &str) -> bool {
        parse_authority(trim_ows(raw_host)).is_some_and(|auth| auth == self.authority)
    }

    pub fn endpoint(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.raw)
    }

    pub fn route_path(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.path)
    }
}

/// Validated `https://` CIMD client_id URL (non-empty path, allowlisted host, no userinfo/query/fragment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCimdUrl {
    pub authority: Authority,
    pub path: String,
}

pub fn parse_cimd_url(raw: &str, allowed_hosts: &[String]) -> Result<ParsedCimdUrl, String> {
    if raw.is_empty() || raw.len() > MAX_URI_BYTES || has_forbidden_uri_char(raw) {
        return Err(
            "CIMD client_id must be a clean https:// URL without userinfo, query, or fragment"
                .into(),
        );
    }
    let Some(rest) = raw.strip_prefix("https://") else {
        return Err("CIMD client_id must use https://".into());
    };
    let Some((auth_raw, tail)) = rest.split_once('/') else {
        return Err("CIMD client_id must include a non-empty path".into());
    };
    if tail.is_empty() {
        return Err("CIMD client_id path must be non-empty".into());
    }
    let path = format!("/{tail}");
    if path.contains("//") || path.split('/').any(|seg| matches!(seg, "." | "..")) {
        return Err("CIMD client_id path must not contain empty or dot segments".into());
    }
    let authority = parse_authority(auth_raw)
        .ok_or_else(|| "CIMD client_id has an invalid authority".to_string())?;
    if authority.host.starts_with('[') || !valid_hostname(&authority.host) {
        return Err("CIMD client_id host must be a valid hostname".into());
    }
    if !allowed_hosts.iter().any(|h| h == &authority.host) {
        return Err(format!(
            "CIMD client_id host {:?} is not in the Owner allowlist",
            authority.host
        ));
    }
    Ok(ParsedCimdUrl { authority, path })
}

/// Validates a host name passed via `--allow-redirect-host` or `--allow-cimd-host`.
///
/// A bare hostname, or exactly the IPv6 loopback literal `[::1]` (RFC 8252 §7.3): no other
/// bracketed or colon-bearing form is admitted.
pub fn validate_allowlist_host(raw: &str) -> io::Result<String> {
    if raw == IPV6_LOOPBACK_LITERAL {
        return Ok(raw.to_string());
    }
    if raw.is_empty()
        || raw.trim() != raw
        || raw.contains('*')
        || raw.contains(':')
        || raw.contains('/')
    {
        return Err(invalid_input(format!(
            "allowlisted host must be a bare hostname without wildcards, scheme, or port: {raw:?}"
        )));
    }
    if !valid_hostname(raw) {
        return Err(invalid_input(format!("invalid hostname {raw:?}")));
    }
    Ok(raw.to_ascii_lowercase())
}

/// The IPv6 loopback literal admitted in the redirect allowlist and in loopback redirect URIs.
pub const IPV6_LOOPBACK_LITERAL: &str = "[::1]";

/// The loopback hosts that may use plain `http://` redirect URIs (RFC 8252 §7.3), and only when
/// the Owner has also allowlisted them with `--allow-redirect-host`.
pub const LOOPBACK_REDIRECT_HOSTS: &[&str] = &["127.0.0.1", "localhost", IPV6_LOOPBACK_LITERAL];

/// True when `host` (canonical lowercase, as [`parse_authority`] returns it) is one of the exact
/// loopback literals in [`LOOPBACK_REDIRECT_HOSTS`].
pub fn is_loopback_redirect_host(host: &str) -> bool {
    LOOPBACK_REDIRECT_HOSTS.contains(&host)
}

/// The scheme of a well-formed redirect URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedirectScheme {
    /// `https://` with any valid host.
    Https,
    /// `http://` whose host is a loopback literal (RFC 8252 §7.3).
    LoopbackHttp,
}

/// A well-formed redirect URI split into its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedRedirectUri<'a> {
    pub scheme: RedirectScheme,
    pub authority: Authority,
    /// Path and query exactly as written after the authority (may be empty).
    pub path_and_query: &'a str,
}

/// Parses the allowlist-independent shape of a redirect URI: a clean `https://` URI, or an
/// `http://` URI whose host is a loopback literal; no userinfo, fragment, wildcard or dot
/// segment. Callers that know the Owner allowlist use [`validate_redirect_uri`].
pub fn parse_redirect_uri(raw: &str) -> Result<ParsedRedirectUri<'_>, String> {
    if raw.is_empty() || raw.len() > MAX_URI_BYTES {
        return Err("redirect_uri must be non-empty and at most 2048 bytes".into());
    }
    if raw
        .bytes()
        .any(|b| !b.is_ascii_graphic() || matches!(b, b'#' | b'*' | b'\\' | b'"' | b'\''))
    {
        return Err("redirect_uri contains forbidden characters, fragment, or wildcards".into());
    }
    let (scheme, rest) = if let Some(rest) = raw.strip_prefix("https://") {
        (RedirectScheme::Https, rest)
    } else if let Some(rest) = raw.strip_prefix("http://") {
        (RedirectScheme::LoopbackHttp, rest)
    } else {
        return Err("redirect_uri must use https:// (or http:// on a loopback host)".into());
    };
    let auth_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (auth_raw, path_and_query) = rest.split_at(auth_end);
    let path = path_and_query
        .split_once('?')
        .map_or(path_and_query, |(before, _)| before);
    if auth_raw.contains('@') {
        return Err("redirect_uri must not contain userinfo".into());
    }
    if path.contains("//") || path.split('/').any(|seg| matches!(seg, "." | "..")) {
        return Err("redirect_uri path must not contain empty or dot segments".into());
    }
    let authority = parse_authority(auth_raw)
        .ok_or_else(|| "redirect_uri has an invalid host authority".to_string())?;
    if scheme == RedirectScheme::LoopbackHttp && !is_loopback_redirect_host(&authority.host) {
        return Err(
            "redirect_uri must use https:// unless its host is 127.0.0.1, localhost or [::1]"
                .into(),
        );
    }
    Ok(ParsedRedirectUri {
        scheme,
        authority,
        path_and_query,
    })
}

/// The one predicate for a valid registered or stored redirect URI: the shape of
/// [`parse_redirect_uri`] plus an exact host match in `allowed_hosts` (the Owner allowlist).
/// Plain `http://` therefore needs both a loopback literal host and that host allowlisted.
pub fn validate_redirect_uri(raw: &str, allowed_hosts: &[String]) -> Result<(), String> {
    let parsed = parse_redirect_uri(raw)?;
    if !allowed_hosts.iter().any(|h| h == &parsed.authority.host) {
        return Err(format!(
            "redirect_uri host {:?} is not in the Owner allowlist",
            parsed.authority.host
        ));
    }
    Ok(())
}

/// Decides whether a `redirect_uri` offered at `/authorize` matches a registered one.
///
/// A registered loopback `http://` URI matches an offered URI with the same scheme, host and
/// path+query and any port (RFC 8252 §7.3: native clients bind an ephemeral port). Every other
/// registered URI needs an exact string match.
pub fn redirect_uri_matches(registered: &str, offered: &str) -> bool {
    if registered == offered {
        return true;
    }
    let Ok(reg) = parse_redirect_uri(registered) else {
        return false;
    };
    if reg.scheme != RedirectScheme::LoopbackHttp {
        return false;
    }
    let Ok(off) = parse_redirect_uri(offered) else {
        return false;
    };
    off.scheme == RedirectScheme::LoopbackHttp
        && off.authority.host == reg.authority.host
        && off.path_and_query == reg.path_and_query
}

/// Validates a canonical `https://` or `http://` authority string (`host` or `host:port`).
pub fn parse_authority(raw: &str) -> Option<Authority> {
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

pub fn valid_hostname(host: &str) -> bool {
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

pub fn valid_subject(subject: &str) -> bool {
    !subject.is_empty()
        && subject.trim() == subject
        && !subject.bytes().any(|b| b.is_ascii_control())
}

pub fn valid_scope(scope: &str) -> bool {
    !scope.is_empty()
        && scope.trim() == scope
        && !scope.split(' ').any(str::is_empty)
        && scope
            .bytes()
            .all(|b| (b == b' ' || b.is_ascii_graphic()) && !matches!(b, b'"' | b'\\'))
}

fn has_forbidden_uri_char(text: &str) -> bool {
    text.bytes().any(|b| {
        !b.is_ascii_graphic() || matches!(b, b'?' | b'#' | b'@' | b'\\' | b'*' | b'"' | b'\'')
    })
}

pub fn trim_ows(value: &str) -> &str {
    value.trim_matches(|c| c == ' ' || c == '\t')
}

/// Checks that the request carries exactly one `Content-Type` matching `expected_media`
/// (with optional `charset=utf-8` parameter).
pub fn content_type_is(headers: &[(&str, &str)], expected_media: &str) -> bool {
    let mut found = None;
    for (name, val) in headers {
        if name.eq_ignore_ascii_case("content-type") {
            if found.is_some() {
                return false;
            }
            found = Some(trim_ows(val));
        }
    }
    let Some(raw) = found else {
        return false;
    };
    let mut parts = raw.split(';');
    let Some(media) = parts.next().map(trim_ows) else {
        return false;
    };
    if !media.eq_ignore_ascii_case(expected_media) {
        return false;
    }
    for param in parts {
        let param = trim_ows(param);
        if param.is_empty() {
            return false;
        }
        let Some((k, v)) = param.split_once('=') else {
            return false;
        };
        let key = trim_ows(k);
        let val = trim_ows(v).trim_matches('"');
        if key.eq_ignore_ascii_case("charset") && !val.eq_ignore_ascii_case("utf-8") {
            return false;
        }
    }
    true
}

/// Strictly parses `application/x-www-form-urlencoded` query or body text, rejecting duplicate
/// parameter names, empty segments, malformed percent-escapes, or non-UTF-8 bytes.
pub fn parse_form_unique(raw: &str) -> Result<BTreeMap<String, String>, &'static str> {
    let mut params = BTreeMap::new();
    if raw.is_empty() {
        return Ok(params);
    }
    for pair in raw.split('&') {
        if pair.is_empty() {
            return Err("empty form parameter");
        }
        let Some((raw_k, raw_v)) = pair.split_once('=') else {
            return Err("form parameter missing '='");
        };
        let key = percent_decode_form(raw_k)?;
        if key.is_empty() {
            return Err("empty form parameter name");
        }
        let val = percent_decode_form(raw_v)?;
        if params.insert(key, val).is_some() {
            return Err("duplicate form parameter");
        }
    }
    Ok(params)
}

fn percent_decode_form(raw: &str) -> Result<String, &'static str> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err("truncated percent escape");
                }
                let hi = hex_val(bytes[i + 1]).ok_or("invalid percent escape")?;
                let lo = hex_val(bytes[i + 2]).ok_or("invalid percent escape")?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b if b.is_ascii_graphic() => {
                out.push(b);
                i += 1;
            }
            _ => return Err("forbidden byte in form parameter"),
        }
    }
    String::from_utf8(out).map_err(|_| "non-UTF-8 form parameter")
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// RFC 3986 percent-encoding for query parameter values (`code`, `iss`, `state`, `error`).
pub fn percent_encode(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

/// Escapes dynamic values for HTML text and double/single-quoted attribute contexts.
pub fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            other => out.push(other),
        }
    }
    out
}

/// Owned HTTP/1.1 request parsed from a loopback TCP stream.
#[derive(Debug)]
pub struct OwnedRequest {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Wire-level parse outcome before routing.
pub enum WireRequest {
    Empty,
    Ready(OwnedRequest),
    Reject(u16, &'static str),
}

/// Reads a single strict HTTP/1.1 request from `stream` under `timeout`, enforcing the 16 KiB
/// header cap, 64 KiB body cap, and rejecting `Content-Length` + `Transfer-Encoding`.
pub fn read_http_request(stream: &mut TcpStream, timeout: Duration) -> io::Result<WireRequest> {
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::new();
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_OAUTH_HEADER_BYTES {
            return Ok(WireRequest::Reject(431, "request headers too large"));
        }
        let n = match read_before_deadline(stream, &mut chunk, deadline) {
            Ok(0) => {
                return Ok(if buf.is_empty() {
                    WireRequest::Empty
                } else {
                    WireRequest::Reject(400, "truncated HTTP request")
                });
            }
            Ok(n) => n,
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                return Ok(WireRequest::Reject(408, "request timeout"));
            }
            Err(e) => return Err(e),
        };
        buf.extend_from_slice(&chunk[..n]);
    };

    if header_end > MAX_OAUTH_HEADER_BYTES {
        return Ok(WireRequest::Reject(431, "request headers too large"));
    }

    let head = match parse_wire_head(&buf[..header_end]) {
        Ok(parsed) => parsed,
        Err((status, msg)) => return Ok(WireRequest::Reject(status, msg)),
    };

    let mut body_bytes = buf.split_off(header_end + 4);
    let body = match head.framing {
        Framing::None => {
            if !body_bytes.is_empty() {
                return Ok(WireRequest::Reject(400, "unexpected request body"));
            }
            Vec::new()
        }
        Framing::ContentLength(len) => {
            if len > MAX_OAUTH_BODY_BYTES {
                return Ok(WireRequest::Reject(413, "request body exceeds 64 KiB cap"));
            }
            if body_bytes.len() > len {
                return Ok(WireRequest::Reject(
                    400,
                    "pipelined or excess request bytes",
                ));
            }
            while body_bytes.len() < len {
                let remaining = len - body_bytes.len();
                let to_read = remaining.min(chunk.len());
                match read_before_deadline(stream, &mut chunk[..to_read], deadline) {
                    Ok(0) => return Ok(WireRequest::Reject(400, "truncated request body")),
                    Ok(n) => body_bytes.extend_from_slice(&chunk[..n]),
                    Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                        return Ok(WireRequest::Reject(408, "request timeout"));
                    }
                    Err(e) => return Err(e),
                }
            }
            body_bytes
        }
        Framing::Chunked => match read_chunked_body(stream, body_bytes, deadline) {
            Ok(decoded) => decoded,
            Err(ChunkReadError::Reject(status, msg)) => {
                return Ok(WireRequest::Reject(status, msg));
            }
            Err(ChunkReadError::Io(e)) => return Err(e),
        },
    };

    let Ok(body_text) = String::from_utf8(body) else {
        return Ok(WireRequest::Reject(400, "request body must be valid UTF-8"));
    };

    Ok(WireRequest::Ready(OwnedRequest {
        method: head.method,
        target: head.target,
        headers: head.headers,
        body: body_text,
    }))
}

/// Writes one HTTP/1.1 response with `Content-Length` and `Connection: close`, then zeroizes the
/// serialized wire bytes and response body buffer in memory.
pub fn write_http_response(
    stream: &mut TcpStream,
    mut response: Response,
    timeout: Duration,
) -> io::Result<()> {
    let _ = stream.set_write_timeout(Some(timeout));
    let reason = status_reason(response.status);
    let mut wire = Vec::with_capacity(256 + response.body.len());
    wire.extend_from_slice(format!("HTTP/1.1 {} {reason}\r\n", response.status).as_bytes());
    for (name, value) in &response.headers {
        if !name.eq_ignore_ascii_case("content-length") && !name.eq_ignore_ascii_case("connection")
        {
            wire.extend_from_slice(name.as_bytes());
            wire.extend_from_slice(b": ");
            wire.extend_from_slice(value.as_bytes());
            wire.extend_from_slice(b"\r\n");
        }
    }
    wire.extend_from_slice(
        format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            response.body.len()
        )
        .as_bytes(),
    );
    wire.extend_from_slice(response.body.as_bytes());
    let write_res = stream.write_all(&wire).and_then(|()| stream.flush());
    wire.zeroize();
    response.body.zeroize();
    let _ = stream.shutdown(Shutdown::Both);
    write_res
}

/// Dispatch helper: turns an `OwnedRequest` into a `Request` borrowing its strings.
pub fn borrow_request<'a>(
    req: &'a OwnedRequest,
    header_buf: &'a mut Vec<(&'a str, &'a str)>,
) -> Request<'a> {
    header_buf.clear();
    header_buf.extend(req.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    Request {
        method: &req.method,
        target: &req.target,
        headers: header_buf.as_slice(),
        body: &req.body,
    }
}

enum Framing {
    None,
    ContentLength(usize),
    Chunked,
}

struct ParsedHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    framing: Framing,
}

fn parse_wire_head(raw: &[u8]) -> Result<ParsedHead, (u16, &'static str)> {
    let text = std::str::from_utf8(raw).map_err(|_| (400, "non-UTF-8 request head"))?;
    let mut lines = text.split("\r\n");
    let req_line = lines.next().ok_or((400, "missing request line"))?;
    let mut parts = req_line.split(' ');
    let method = parts.next().ok_or((400, "missing method"))?;
    let target = parts.next().ok_or((400, "missing target"))?;
    let version = parts.next().ok_or((400, "missing HTTP version"))?;
    if parts.next().is_some() {
        return Err((400, "malformed request line"));
    }
    if method.is_empty() || !method.bytes().all(is_tchar) {
        return Err((400, "invalid HTTP method"));
    }
    if !target.starts_with('/') || target.bytes().any(|b| !b.is_ascii_graphic() || b == b'#') {
        return Err((400, "invalid request target"));
    }
    if version != "HTTP/1.1" {
        return Err((505, "HTTP/1.1 required"));
    }

    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
    let mut has_cl = false;
    let mut has_te = false;
    let mut te_chunked = false;

    for line in lines {
        if line.is_empty() || line.starts_with(' ') || line.starts_with('\t') {
            return Err((400, "invalid header line"));
        }
        let Some((name, val_raw)) = line.split_once(':') else {
            return Err((400, "header missing ':'"));
        };
        if name.is_empty() || !name.bytes().all(is_tchar) {
            return Err((400, "invalid header name"));
        }
        let value = trim_ows(val_raw);
        if !valid_header_value(value) {
            return Err((400, "invalid header value"));
        }
        if name.eq_ignore_ascii_case("content-length") {
            if has_cl {
                return Err((400, "duplicate Content-Length header"));
            }
            has_cl = true;
            let len = parse_content_length(value).ok_or((400, "invalid Content-Length"))?;
            content_length = Some(len);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if has_te {
                return Err((400, "duplicate Transfer-Encoding header"));
            }
            has_te = true;
            if value.eq_ignore_ascii_case("chunked") {
                te_chunked = true;
            }
        } else if name.eq_ignore_ascii_case("expect") {
            return Err((417, "Expect header not supported"));
        }
        headers.push((name.to_string(), value.to_string()));
    }

    if has_cl && has_te {
        return Err((
            400,
            "Content-Length and Transfer-Encoding cannot both be present",
        ));
    }
    let framing = if has_te {
        if !te_chunked {
            return Err((501, "only chunked Transfer-Encoding is supported"));
        }
        Framing::Chunked
    } else if let Some(len) = content_length {
        if len == 0 {
            Framing::None
        } else {
            Framing::ContentLength(len)
        }
    } else {
        Framing::None
    };

    Ok(ParsedHead {
        method: method.to_string(),
        target: target.to_string(),
        headers,
        framing,
    })
}

enum ChunkReadError {
    Reject(u16, &'static str),
    Io(io::Error),
}

fn read_chunked_body(
    stream: &mut TcpStream,
    mut raw: Vec<u8>,
    deadline: Instant,
) -> Result<Vec<u8>, ChunkReadError> {
    let mut decoded = Vec::new();
    let mut pos = 0usize;
    let mut buf = [0u8; READ_CHUNK_BYTES];

    loop {
        let line_end = loop {
            if let Some(rel) = find_crlf(&raw[pos..]) {
                break pos + rel;
            }
            if raw.len() - pos > MAX_CHUNK_LINE_BYTES {
                return Err(ChunkReadError::Reject(400, "chunk size line too long"));
            }
            read_more_chunk(stream, &mut raw, &mut buf, deadline)?;
        };
        let size_line = &raw[pos..line_end];
        let size =
            parse_chunk_size(size_line).ok_or(ChunkReadError::Reject(400, "invalid chunk size"))?;
        pos = line_end + 2;

        if size == 0 {
            while raw.len() - pos < 2 {
                read_more_chunk(stream, &mut raw, &mut buf, deadline)?;
            }
            if &raw[pos..pos + 2] != b"\r\n" {
                return Err(ChunkReadError::Reject(400, "chunk trailers not supported"));
            }
            if pos + 2 != raw.len() {
                return Err(ChunkReadError::Reject(
                    400,
                    "excess bytes after chunked body",
                ));
            }
            return Ok(decoded);
        }

        if decoded.len().saturating_add(size) > MAX_OAUTH_BODY_BYTES {
            return Err(ChunkReadError::Reject(
                413,
                "chunked body exceeds 64 KiB cap",
            ));
        }

        while raw.len() - pos < size + 2 {
            read_more_chunk(stream, &mut raw, &mut buf, deadline)?;
        }
        decoded.extend_from_slice(&raw[pos..pos + size]);
        if &raw[pos + size..pos + size + 2] != b"\r\n" {
            return Err(ChunkReadError::Reject(400, "missing CRLF after chunk data"));
        }
        pos += size + 2;
        if pos >= 4096 {
            raw.drain(..pos);
            pos = 0;
        }
    }
}

fn read_more_chunk(
    stream: &mut TcpStream,
    raw: &mut Vec<u8>,
    buf: &mut [u8],
    deadline: Instant,
) -> Result<(), ChunkReadError> {
    match read_before_deadline(stream, buf, deadline) {
        Ok(0) => Err(ChunkReadError::Reject(400, "truncated chunked body")),
        Ok(n) => {
            raw.extend_from_slice(&buf[..n]);
            Ok(())
        }
        Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
            Err(ChunkReadError::Reject(408, "request timeout"))
        }
        Err(e) => Err(ChunkReadError::Io(e)),
    }
}

fn parse_chunk_size(line: &[u8]) -> Option<usize> {
    if line.is_empty() || !line.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let text = std::str::from_utf8(line).ok()?;
    usize::from_str_radix(text, 16).ok()
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

fn read_before_deadline(
    stream: &mut TcpStream,
    buf: &mut [u8],
    deadline: Instant,
) -> io::Result<usize> {
    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
        return Err(io::Error::new(ErrorKind::TimedOut, "I/O deadline exceeded"));
    };
    if remaining.is_zero() {
        return Err(io::Error::new(ErrorKind::TimedOut, "I/O deadline exceeded"));
    }
    stream.set_read_timeout(Some(remaining))?;
    stream.read(buf)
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
        .all(|b| b == b'\t' || (0x20..=0x7e).contains(&b))
}

fn parse_content_length(raw: &str) -> Option<usize> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<usize>().ok()
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        417 => "Expectation Failed",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        505 => "HTTP Version Not Supported",
        _ => "Response",
    }
}

fn invalid_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, msg.into())
}
