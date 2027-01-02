//! Client ID Metadata Document (CIMD) resolution over strict TLS (`rustls` + `webpki-roots`).
//!
//! Fails closed unless `client_id` is a clean `https://` URL with a non-empty path whose host is
//! explicitly listed in `--allow-cimd-host` (zero SSRF). HTTP fetching is abstracted behind
//! [`CimdFetcher`] so unit and integration tests exercise CIMD deterministically without live
//! network access.

use super::http::{ParsedCimdUrl, parse_cimd_url, trim_ows};
use super::store::{TokenEndpointAuthMethod, validate_client_redirect_uris};
use crate::http::parse_json_unique;
use rustls::client::Resumption;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Maximum accepted CIMD HTTP response body bytes (32 KiB).
pub const MAX_CIMD_BODY_BYTES: usize = 32 * 1024;
/// Default network timeout for fetching a CIMD document over HTTPS.
pub const DEFAULT_CIMD_TIMEOUT: Duration = Duration::from_secs(5);

const MAX_CIMD_HEADER_BYTES: usize = 16 * 1024;
const READ_BUF_BYTES: usize = 4_096;

/// Abstraction over fetching a validated `https://` Client ID Metadata Document.
pub trait CimdFetcher: Send + Sync {
    fn fetch(&self, url: &str) -> io::Result<String>;
}

/// Validated metadata extracted from a CIMD JSON document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedCimdClient {
    pub name: String,
    pub client_id: String,
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: TokenEndpointAuthMethod,
}

/// Resolves and strictly validates a CIMD `client_id`:
/// 1. Validates clean `https://` URL with non-empty path and Owner-allowlisted host BEFORE any I/O.
/// 2. Fetches document through `fetcher` and enforces the `<= 32 KiB` body cap.
/// 3. Parses with `parse_json_unique` (refusing duplicate keys).
/// 4. Verifies `doc["client_id"] == client_id` and validates `redirect_uris` against the redirect
///    host allowlist.
pub fn resolve_cimd_client(
    client_id: &str,
    allowed_cimd_hosts: &[String],
    allowed_redirect_hosts: &[String],
    fetcher: &dyn CimdFetcher,
) -> Result<ResolvedCimdClient, String> {
    let _parsed = parse_cimd_url(client_id, allowed_cimd_hosts)?;
    let body = fetcher
        .fetch(client_id)
        .map_err(|e| format!("CIMD metadata fetch failed: {e}"))?;
    if body.len() > MAX_CIMD_BODY_BYTES {
        return Err("CIMD metadata document exceeds 32 KiB limit".into());
    }
    let value = parse_json_unique(&body).map_err(|_| {
        "CIMD metadata document is not valid JSON or has duplicate keys".to_string()
    })?;
    let obj = value
        .as_object()
        .ok_or_else(|| "CIMD metadata document must be a JSON object".to_string())?;

    let doc_client_id = obj
        .get("client_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "CIMD metadata document is missing string client_id".to_string())?;
    if doc_client_id != client_id {
        return Err("CIMD metadata client_id does not match requested client_id".into());
    }

    let raw_uris = obj
        .get("redirect_uris")
        .and_then(Value::as_array)
        .ok_or_else(|| "CIMD metadata document is missing redirect_uris array".to_string())?;
    let mut redirect_uris = Vec::with_capacity(raw_uris.len());
    for item in raw_uris {
        let uri = item
            .as_str()
            .ok_or_else(|| "CIMD redirect_uris must contain only strings".to_string())?;
        redirect_uris.push(uri.to_string());
    }
    validate_client_redirect_uris(&redirect_uris, allowed_redirect_hosts)?;

    if let Some(auth_val) = obj.get("token_endpoint_auth_method") {
        let method = auth_val
            .as_str()
            .ok_or_else(|| "CIMD token_endpoint_auth_method must be a string".to_string())?;
        if method != "none" {
            return Err(format!(
                "CIMD clients must use token_endpoint_auth_method \"none\" (got {method:?})"
            ));
        }
    }

    validate_optional_string_includes(obj.get("grant_types"), "authorization_code", "grant_types")?;
    validate_optional_string_includes(obj.get("response_types"), "code", "response_types")?;

    Ok(ResolvedCimdClient {
        name: obj
            .get("client_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        client_id: client_id.to_string(),
        redirect_uris,
        token_endpoint_auth_method: TokenEndpointAuthMethod::None,
    })
}

pub(crate) fn validate_optional_string_includes(
    raw: Option<&Value>,
    required: &str,
    field: &str,
) -> Result<(), String> {
    let Some(val) = raw else {
        return Ok(());
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("{field} must be a JSON array of strings"))?;
    if arr.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    let mut seen = BTreeSet::new();
    let mut has_required = false;
    for item in arr {
        let text = item
            .as_str()
            .ok_or_else(|| format!("{field} items must be strings"))?;
        if text.is_empty() {
            return Err(format!("{field} items must not be empty"));
        }
        if !seen.insert(text) {
            return Err(format!("duplicate {field} value {text:?}"));
        }
        if text == required {
            has_required = true;
        }
    }
    if !has_required {
        return Err(format!("{field} must include {required:?}"));
    }
    Ok(())
}

#[allow(dead_code)]
pub(crate) fn validate_optional_string_subset(
    raw: Option<&Value>,
    allowed: &[&str],
    field: &str,
) -> Result<(), String> {
    let Some(val) = raw else {
        return Ok(());
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("{field} must be a JSON array of strings"))?;
    if arr.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    let mut seen = BTreeSet::new();
    for item in arr {
        let text = item
            .as_str()
            .ok_or_else(|| format!("{field} items must be strings"))?;
        if !allowed.contains(&text) {
            return Err(format!("unsupported {field} value {text:?}"));
        }
        if !seen.insert(text) {
            return Err(format!("duplicate {field} value {text:?}"));
        }
    }
    Ok(())
}

/// Production HTTPS CIMD fetcher built on `rustls` + `webpki-roots` (ring provider, no redirects,
/// strict timeout, and strict 32 KiB response body cap).
#[derive(Clone, Debug)]
pub struct RustlsCimdFetcher {
    timeout: Duration,
}

impl Default for RustlsCimdFetcher {
    fn default() -> Self {
        Self::new(DEFAULT_CIMD_TIMEOUT)
    }
}

impl RustlsCimdFetcher {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }
}

fn shared_tls_config() -> io::Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    let result = CONFIG.get_or_init(|| {
        let roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS protocol config error: {e}"))?;
        let mut config = builder.with_root_certificates(roots).with_no_client_auth();
        config.resumption = Resumption::disabled();
        Ok(Arc::new(config))
    });
    match result {
        Ok(cfg) => Ok(Arc::clone(cfg)),
        Err(msg) => Err(io::Error::other(msg.clone())),
    }
}

impl CimdFetcher for RustlsCimdFetcher {
    fn fetch(&self, url: &str) -> io::Result<String> {
        let parsed = parse_https_for_fetch(url)?;
        let port = parsed.authority.port.unwrap_or(443);
        let addr_spec = format!("{}:{port}", parsed.authority.host);
        let addrs: Vec<_> = addr_spec
            .to_socket_addrs()
            .map_err(|e| io::Error::other(format!("DNS resolution failed for {addr_spec}: {e}")))?
            .collect();
        if addrs.is_empty() {
            return Err(io::Error::new(
                ErrorKind::AddrNotAvailable,
                "CIMD host resolved to no addresses",
            ));
        }

        let deadline = Instant::now() + self.timeout;
        let mut last_err = None;
        let mut stream_opt = None;
        for addr in addrs {
            let remaining = remaining_timeout(deadline)?;
            match TcpStream::connect_timeout(&addr, remaining) {
                Ok(s) => {
                    stream_opt = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let mut tcp = stream_opt.ok_or_else(|| {
            last_err.unwrap_or_else(|| io::Error::new(ErrorKind::TimedOut, "CIMD connect failed"))
        })?;
        tcp.set_read_timeout(Some(remaining_timeout(deadline)?))?;
        tcp.set_write_timeout(Some(remaining_timeout(deadline)?))?;

        let tls_config = shared_tls_config()?;
        let server_name = ServerName::try_from(parsed.authority.host.clone())
            .map_err(|_| io::Error::new(ErrorKind::InvalidInput, "invalid TLS SNI hostname"))?;
        let mut conn = ClientConnection::new(tls_config, server_name)
            .map_err(|e| io::Error::other(format!("TLS handshake init failed: {e}")))?;
        let mut tls = rustls::Stream::new(&mut conn, &mut tcp);

        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
            parsed.path,
            parsed.authority.canonical()
        );
        tls.write_all(request.as_bytes())?;
        tls.flush()?;

        read_http_200_body(&mut tls, deadline)
    }
}

fn parse_https_for_fetch(url: &str) -> io::Result<ParsedCimdUrl> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "CIMD URL must use https://",
        ));
    };
    let Some((auth_raw, _)) = rest.split_once('/') else {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "CIMD URL must include a non-empty path",
        ));
    };
    let host_only = auth_raw.split_once(':').map_or(auth_raw, |(h, _)| h);
    let host_lower = host_only.to_ascii_lowercase();
    parse_cimd_url(url, &[host_lower]).map_err(|e| io::Error::new(ErrorKind::InvalidInput, e))
}

fn remaining_timeout(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::Error::new(ErrorKind::TimedOut, "CIMD fetch deadline exceeded"))
}

fn read_http_200_body<R: Read>(reader: &mut R, deadline: Instant) -> io::Result<String> {
    let mut raw = Vec::new();
    let mut buf = [0u8; READ_BUF_BYTES];
    let header_end = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() > MAX_CIMD_HEADER_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "CIMD response headers exceed limit",
            ));
        }
        let _ = remaining_timeout(deadline)?;
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "truncated CIMD HTTP response",
            ));
        }
        raw.extend_from_slice(&buf[..n]);
    };

    let head = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "non-UTF-8 CIMD response headers"))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok());
    if status_code != Some(200) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("CIMD endpoint returned non-200 status: {status_code:?}"),
        ));
    }

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, val)) = line.split_once(':') else {
            continue;
        };
        let val = trim_ows(val);
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = val.parse::<usize>().map_err(|_| {
                io::Error::new(ErrorKind::InvalidData, "invalid CIMD Content-Length")
            })?;
            if content_length.replace(parsed).is_some() {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "duplicate CIMD Content-Length",
                ));
            }
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && val.eq_ignore_ascii_case("chunked")
        {
            chunked = true;
        }
    }
    if content_length.is_some() && chunked {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "CIMD response has both Content-Length and Transfer-Encoding",
        ));
    }

    let mut tail = raw.split_off(header_end + 4);
    let body_bytes = if chunked {
        read_capped_chunked(reader, tail, deadline)?
    } else if let Some(len) = content_length {
        if len > MAX_CIMD_BODY_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "CIMD response exceeds 32 KiB body cap",
            ));
        }
        while tail.len() < len {
            let _ = remaining_timeout(deadline)?;
            let want = (len - tail.len()).min(buf.len());
            let n = reader.read(&mut buf[..want])?;
            if n == 0 {
                return Err(io::Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated CIMD response body",
                ));
            }
            tail.extend_from_slice(&buf[..n]);
        }
        tail.truncate(len);
        tail
    } else {
        loop {
            if tail.len() > MAX_CIMD_BODY_BYTES {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "CIMD response exceeds 32 KiB body cap",
                ));
            }
            let _ = remaining_timeout(deadline)?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
        }
        tail
    };

    String::from_utf8(body_bytes)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "CIMD response body is not UTF-8"))
}

fn read_capped_chunked<R: Read>(
    reader: &mut R,
    mut raw: Vec<u8>,
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut buf = [0u8; READ_BUF_BYTES];
    loop {
        let line_end = loop {
            if let Some(rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") {
                break pos + rel;
            }
            if raw.len() - pos > 128 {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "CIMD chunk size line too long",
                ));
            }
            let _ = remaining_timeout(deadline)?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                return Err(io::Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated CIMD chunked body",
                ));
            }
            raw.extend_from_slice(&buf[..n]);
        };
        let size_str = std::str::from_utf8(&raw[pos..line_end])
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "bad CIMD chunk header"))?;
        let hex_only = size_str.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_only, 16)
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "bad CIMD chunk size"))?;
        pos = line_end + 2;
        if size == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(size) > MAX_CIMD_BODY_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "CIMD chunked response exceeds 32 KiB body cap",
            ));
        }
        while raw.len() - pos < size + 2 {
            let _ = remaining_timeout(deadline)?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                return Err(io::Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated CIMD chunk data",
                ));
            }
            raw.extend_from_slice(&buf[..n]);
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size + 2;
    }
}

#[cfg(test)]
mod extra_grant_types_tests {
    use super::*;

    struct StubFetcher(String);
    impl CimdFetcher for StubFetcher {
        fn fetch(&self, _url: &str) -> io::Result<String> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn cimd_accepts_extra_grant_types_like_jwt_bearer_when_auth_code_present() {
        let doc = serde_json::json!({
            "client_id": "https://claude.ai/oauth/client-metadata.json",
            "client_name": "Claude",
            "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"],
            "token_endpoint_auth_method": "none",
            "grant_types": [
                "authorization_code",
                "refresh_token",
                "urn:ietf:params:oauth:grant-type:jwt-bearer"
            ],
            "response_types": ["code"]
        });
        let allow = vec!["claude.ai".to_string()];
        let fetcher = StubFetcher(doc.to_string());
        let resolved = resolve_cimd_client(
            "https://claude.ai/oauth/client-metadata.json",
            &allow,
            &allow,
            &fetcher,
        )
        .expect("Claude CIMD with extra jwt-bearer grant_type should be accepted");
        assert_eq!(resolved.name, "Claude");
    }

    #[test]
    fn cimd_rejects_grant_types_missing_authorization_code() {
        let doc = serde_json::json!({
            "client_id": "https://claude.ai/oauth/client-metadata.json",
            "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"],
            "token_endpoint_auth_method": "none",
            "grant_types": ["urn:ietf:params:oauth:grant-type:jwt-bearer"],
            "response_types": ["code"]
        });
        let allow = vec!["claude.ai".to_string()];
        let fetcher = StubFetcher(doc.to_string());
        let err = resolve_cimd_client(
            "https://claude.ai/oauth/client-metadata.json",
            &allow,
            &allow,
            &fetcher,
        )
        .unwrap_err();
        assert!(err.contains("authorization_code"), "unexpected err: {err}");
    }
}
