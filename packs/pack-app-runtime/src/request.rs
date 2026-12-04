//! What reaches the handler, and what of its answer reaches the caller. PORT of the rules of old
//! `crates/oneiron-server/src/api/artifacts/backend.rs` (`serve`, `application_query`, `strip_hop_headers`) and the
//! query rule of `route.rs` (`selector_query_pair`, `decode_component`): no credential of the vault, link
//! capability, forwarding attestation or cookie of the host crosses to the guest (APP-I2); the router's control
//! query never reaches the app; the guest sets no cookie on the host. The HTTP route, its redirect and its content
//! policy are the host's (brief 3, PORT row: "replace").

use crate::forms::{AppRequest, AppResponse, GuestRequest, Header};

/// The host the guest is told it is reached at (old: `HOST: artifact.invalid`).
pub const GUEST_HOST: &str = "artifact.invalid";

/// Hop-by-hop headers, taken off both ways (old `strip_hop_headers`'s fixed list).
const HOP_HEADERS: [&str; 8] =
    ["connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailer", "transfer-encoding", "upgrade"];

/// The router's control pairs of a query (old `selector_query_pair`): never the app's.
const CONTROL_QUERY_KEYS: [&str; 3] = ["channel", "forkHash", "blobVersion"];

/// The request the guest sees: hop headers and every header a `connection` header nominates taken off; then
/// `authorization`, `cookie`, `origin`, `referer`, `forwarded`, `x-forwarded-*` and `x-oneiron-*`; then `host`
/// set to [`GUEST_HOST`] and `connection: close`; the query without the router's control pairs and empty parts.
/// Header names are matched without regard to case, as the old header map did.
pub fn guest_request(request: &AppRequest) -> GuestRequest {
    let mut headers = without_hop_headers(&request.headers);
    headers.retain(|header| !is_private(&header.name.to_ascii_lowercase()));
    headers.retain(|header| !header.name.eq_ignore_ascii_case("host"));
    headers.push(Header { name: "host".to_owned(), value: GUEST_HOST.as_bytes().to_vec() });
    headers.push(Header { name: "connection".to_owned(), value: b"close".to_vec() });
    let query = application_query(&request.query);
    let target = if query.is_empty() { request.path.clone() } else { format!("{}?{query}", request.path) };
    GuestRequest { method: request.method.clone(), target, headers, body: request.body.clone() }
}

/// The guest's response as the caller gets it: hop headers and `set-cookie` taken off (old `serve`).
pub fn caller_response(response: AppResponse) -> AppResponse {
    let mut headers = without_hop_headers(&response.headers);
    headers.retain(|header| !header.name.eq_ignore_ascii_case("set-cookie"));
    AppResponse { headers, ..response }
}

/// A header no guest sees: a credential, a cookie, where the request came from, a forwarding attestation.
fn is_private(lowercase: &str) -> bool {
    matches!(lowercase, "authorization" | "cookie" | "origin" | "referer" | "forwarded")
        || lowercase.starts_with("x-forwarded-")
        || lowercase.starts_with("x-oneiron-")
}

/// Old `strip_hop_headers`: every header a `connection` value nominates (comma separated, trimmed), then the
/// fixed list.
fn without_hop_headers(headers: &[Header]) -> Vec<Header> {
    let nominated: Vec<String> = headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("connection"))
        .filter_map(|header| std::str::from_utf8(&header.value).ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    headers
        .iter()
        .filter(|header| {
            let name = header.name.to_ascii_lowercase();
            !HOP_HEADERS.contains(&name.as_str()) && !nominated.contains(&name)
        })
        .cloned()
        .collect()
}

/// Old `application_query`: the parts of the query, `&`-separated, without the router's control pairs and empty
/// parts, joined again.
pub fn application_query(query: &str) -> String {
    query.split('&').filter(|part| !part.is_empty() && !is_control_pair(part)).collect::<Vec<_>>().join("&")
}

/// Old `selector_query_pair`: the pair's key, percent-decoded, is a control key; a key that does not decode is
/// not one.
fn is_control_pair(part: &str) -> bool {
    decode_component(part.split('=').next().unwrap_or_default()).is_some_and(|key| CONTROL_QUERY_KEYS.contains(&key.as_str()))
}

/// Old `decode_component`: `%` and two hex digits of either case is one byte; a `%` without two digits after it,
/// or bytes that are not UTF-8, do not decode. `+` stays `+`.
fn decode_component(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut pos = 0;
    while pos < bytes.len() {
        if bytes[pos] == b'%' {
            let digits = bytes.get(pos + 1..pos + 3)?;
            let (high, low) = (nibble(digits[0])?, nibble(digits[1])?);
            decoded.push((high << 4) | low);
            pos += 3;
        } else {
            decoded.push(bytes[pos]);
            pos += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn nibble(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|digit| digit as u8)
}
