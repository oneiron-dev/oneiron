//! What reaches the handler, and what of its answer reaches the caller. PORT of the rules of old
//! `crates/oneiron-server/src/api/artifacts/backend.rs` (`serve`, `application_query`, `strip_hop_headers`) and the
//! query rule of `route.rs` (`selector_query_pair`, `decode_component`): no credential of the vault, link
//! capability, forwarding attestation or cookie of the host crosses to the guest (APP-I2); the router's control
//! query never reaches the app; the guest sets no cookie on the host. The HTTP route, its redirect and its content
//! policy are the host's (brief 3, PORT row: "replace").

use crate::forms::{AppRequest, AppResponse, GuestRequest, Header};
use core_pack_api::base::hex::nibble_any_case;
use std::collections::BTreeSet;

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
/// Header names are matched without regard to case, as the old header map did. None when the path is not
/// app-relative ([`is_app_path`]) or a header's name or value does not read as one ([`is_header`]): the old HTTP
/// layer let neither through.
pub fn guest_request(request: &AppRequest) -> Option<GuestRequest> {
    if !is_app_path(&request.path) || !request.headers.iter().all(is_header) {
        return None;
    }
    let mut headers = without_hop_headers(&request.headers);
    headers.retain(|header| !is_private(&header.name.to_ascii_lowercase()));
    headers.retain(|header| !header.name.eq_ignore_ascii_case("host"));
    headers.push(Header { name: "host".to_owned(), value: GUEST_HOST.as_bytes().to_vec() });
    headers.push(Header { name: "connection".to_owned(), value: b"close".to_vec() });
    let query = application_query(&request.query);
    let target = if query.is_empty() { request.path.clone() } else { format!("{}?{query}", request.path) };
    Some(GuestRequest { method: request.method.clone(), target, headers, body: request.body.clone() })
}

/// The old rule of the guest's path (old `route.rs` `ArtifactRoute::parse` and `BundlePath::parse`, old
/// `backend.rs`'s target `/{encoded_path}` parsed as a URI): `/`, then URI path characters only (unreserved,
/// percent-encoded, sub-delims, `:`, `@`, `/`): no query, no fragment, no scheme or host (`//` first is an
/// authority); each segment percent-decodes to UTF-8.
pub fn is_app_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else { return false };
    let path_byte = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/%".contains(&byte);
    !rest.starts_with('/') && rest.bytes().all(path_byte) && rest.split('/').all(|segment| decode_component(segment).is_some())
}

/// The old header map's rule (`HeaderName`, `HeaderValue`): a name of token characters, not empty; a value of
/// visible ASCII, space, tab and bytes from 0x80 (no other control byte, no DEL).
pub fn is_header(header: &Header) -> bool {
    is_token(&header.name) && header.value.iter().all(|&byte| byte == b'\t' || (byte >= 0x20 && byte != 0x7f))
}

/// A header name of the old `HeaderName::from_bytes`: one or more token characters.
fn is_token(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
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
/// fixed list. As the old code read them: a `connection` value that is not visible ASCII (old
/// `HeaderValue::to_str`) nominates nothing, and a nominated name that is no header name is none. The nominations
/// are a set; the headers keep their order.
fn without_hop_headers(headers: &[Header]) -> Vec<Header> {
    let nominated: BTreeSet<String> = headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("connection"))
        .filter(|header| header.value.iter().all(|&byte| byte == b'\t' || (0x20..0x7f).contains(&byte)))
        .filter_map(|header| std::str::from_utf8(&header.value).ok())
        .flat_map(|value| value.split(','))
        .map(|name| name.trim_matches([' ', '\t']).to_ascii_lowercase())
        .filter(|name| is_token(name))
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
            let (high, low) = (nibble_any_case(digits[0])?, nibble_any_case(digits[1])?);
            decoded.push((high << 4) | low);
            pos += 3;
        } else {
            decoded.push(bytes[pos]);
            pos += 1;
        }
    }
    String::from_utf8(decoded).ok()
}
