// PORTED FROM crates/oneiron-server/src/connector_call_host/issuer_watch.rs @ fc850abbb26
// WAITS FOR its caller: G124 (the issuer's binding) and TOOLS-N5 (a far answer that hands the 401 challenge), and G19.
//! The parse of a changed issuer, the read left out: at a send the server refused with HTTP 401 and a `Bearer`
//! challenge, the server's own protected-resource metadata (RFC 9728) is read at the well-known URL derived from
//! the installed endpoint, never the URL the challenge names, so the read stays on the server's origin; with no
//! credential and no redirect (the request is the host's, through the broker). When the metadata names the endpoint
//! as its resource and no longer lists the issuer a binding answers for, the tools that depend on it are held and
//! ask again (the binding is Secret's). This module holds the URL, the challenge parse and the reply's parse.

use serde::Deserialize;
use url::Url;

use crate::bounds::ParseBounds;

/// The RFC 9728 §3.1 well-known path the metadata is read at.
pub const RESOURCE_METADATA_PATH: &str = "/.well-known/oauth-protected-resource";

/// The protected-resource metadata keys the watch reads.
#[derive(Deserialize)]
struct ResourceMetadata {
    resource: String,
    #[serde(default)]
    authorization_servers: Vec<String>,
}

/// The RFC 9728 §3.1 metadata URL of `endpoint`: the well-known path goes between its host and its path, its query
/// kept, a lone `/` path dropped. `None` for an endpoint that is not an http(s) URL with a host, or that carries a
/// fragment.
pub fn resource_metadata_url(endpoint: &str) -> Option<String> {
    let mut url = Url::parse(endpoint).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() || url.fragment().is_some() {
        return None;
    }
    let path = match url.path() {
        "/" => String::new(),
        path => path.to_owned(),
    };
    url.set_path(&format!("{RESOURCE_METADATA_PATH}{path}"));
    Some(url.into())
}

/// Whether a refusal with `status` and these `WWW-Authenticate` field values asks for the metadata read: a 401
/// whose fields open a `Bearer` challenge anywhere in their challenge lists (RFC 9110 §11.6.1: one field may carry
/// several challenges, and the fields may repeat). Any other refusal reads nothing.
pub fn refusal_reads_metadata(status: u16, www_authenticate: &[&str]) -> bool {
    status == 401
        && www_authenticate.iter().flat_map(|value| challenge_schemes(value)).any(|scheme| scheme.eq_ignore_ascii_case("bearer"))
}

/// The auth schemes one `WWW-Authenticate` value names, in order. A list element whose first token is not followed
/// by `=` opens a challenge; any other element is a parameter of the challenge before it. A comma inside a quoted
/// string separates nothing. One pass over the value.
pub fn challenge_schemes(value: &str) -> Vec<&str> {
    let mut schemes = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    let ends = value.bytes().chain(std::iter::once(b','));
    for (at, byte) in ends.enumerate() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        if byte == b'"' {
            quoted = true;
        } else if byte == b',' {
            let element = value[start..at].trim_start_matches([' ', '\t']);
            let word_end = element.find(['=', ' ', '\t']).unwrap_or(element.len());
            let (word, rest) = element.split_at(word_end);
            if !word.is_empty() && !rest.trim_start_matches([' ', '\t']).starts_with('=') {
                schemes.push(word);
            }
            start = at + 1;
        }
    }
    schemes
}

/// The issuers the metadata reply lists for `endpoint`, and the witness line of that read: `None` unless it
/// answered 200 with JSON within `metadata_bytes` (`body_was_cut`: the host stopped reading there), naming exactly
/// `endpoint` as its resource (RFC 9728 §3.3) and at least one issuer. `metadata_url` is what
/// [`resource_metadata_url`] gave. Whether a listed issuer is the value the send presented (a server reflecting the
/// credential) is the broker's check, not this one.
pub fn listed_issuers(
    endpoint: &str,
    metadata_url: &str,
    status: u16,
    body: &[u8],
    body_was_cut: bool,
    bounds: &ParseBounds,
) -> Option<(Vec<String>, String)> {
    if status != 200 || body_was_cut || body.len() > bounds.metadata_bytes {
        return None;
    }
    let metadata: ResourceMetadata = serde_json::from_slice(body).ok()?;
    if metadata.resource != endpoint || metadata.authorization_servers.is_empty() {
        return None;
    }
    let url = Url::parse(metadata_url).ok()?;
    let witness = format!(
        "protected-resource metadata at {}{} lists {:?}",
        url.origin().ascii_serialization(),
        url.path(),
        metadata.authorization_servers
    );
    Some((metadata.authorization_servers, witness))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_metadata_url_stays_on_the_endpoints_origin() {
        assert_eq!(resource_metadata_url("https://tools.example.com/").unwrap(), "https://tools.example.com/.well-known/oauth-protected-resource");
        assert_eq!(
            resource_metadata_url("https://tools.example.com/mcp?x=1").unwrap(),
            "https://tools.example.com/.well-known/oauth-protected-resource/mcp?x=1"
        );
        assert_eq!(resource_metadata_url("ftp://tools.example.com/"), None);
        assert_eq!(resource_metadata_url("https://tools.example.com/#f"), None);
        assert_eq!(resource_metadata_url("not a url"), None);
    }

    #[test]
    fn only_a_401_with_a_bearer_challenge_reads_the_metadata() {
        assert!(refusal_reads_metadata(401, &["Basic realm=\"a, Bearer\", Bearer error=\"invalid_token\""]));
        assert!(refusal_reads_metadata(401, &["Basic realm=x", "bearer"]));
        assert!(!refusal_reads_metadata(401, &["Basic realm=\"Bearer, x\""]));
        assert!(!refusal_reads_metadata(403, &["Bearer"]));
        assert_eq!(challenge_schemes("Newauth realm=\"apps\", type=1, title=\"Login, here\", Basic realm=\"simple\""), ["Newauth", "Basic"]);
    }

    #[test]
    fn a_metadata_reply_counts_only_whole_for_this_endpoint_with_an_issuer() {
        let endpoint = "https://tools.example.com/mcp";
        let url = resource_metadata_url(endpoint).unwrap();
        let bounds = ParseBounds::default();
        let body = br#"{"resource":"https://tools.example.com/mcp","authorization_servers":["https://login.example.com"]}"#;
        let (issuers, witness) = listed_issuers(endpoint, &url, 200, body, false, &bounds).unwrap();
        assert_eq!(issuers, ["https://login.example.com"]);
        assert!(witness.starts_with("protected-resource metadata at https://tools.example.com/.well-known/oauth-protected-resource/mcp lists"));
        assert_eq!(listed_issuers(endpoint, &url, 302, body, false, &bounds), None);
        assert_eq!(listed_issuers(endpoint, &url, 200, body, true, &bounds), None);
        assert_eq!(listed_issuers("https://tools.example.com/other", &url, 200, body, false, &bounds), None);
        assert_eq!(listed_issuers(endpoint, &url, 200, br#"{"resource":"https://tools.example.com/mcp"}"#, false, &bounds), None);
        let small = ParseBounds { metadata_bytes: 10, ..ParseBounds::default() };
        assert_eq!(listed_issuers(endpoint, &url, 200, body, false, &small), None);
    }
}
