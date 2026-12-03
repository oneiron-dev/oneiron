//! The outside origins a seal may ask. Ported from the old fetcher's rule 1 (`crates/oneiron-seal/src/native/
//! fetch.rs`, `origin_allowed`) and its redirect loop: only a listed origin is asked, compared as scheme, host and
//! port (the scheme's own port when none is written), never by path or query; only http and https. Every hop of a
//! redirect is checked again against the list; a 301, 302 or 303 after a POST goes on as a GET with no body. A
//! hostile PDF may name any address in a certificate: an address it names is not listed by being named.
// The old fetcher's address classes, pinned names and cache of 64 answers for 300 s are the broker's and the
// core's (brief section 3, REWRITE): not carried here.
use url::Url;

/// True when `url` is at one of `origins`: the same scheme, host and port.
pub fn listed(origins: &[Url], url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    origins.iter().any(|origin| origin.scheme() == url.scheme() && origin.host_str() == url.host_str() && origin.port_or_known_default() == url.port_or_known_default())
}

/// The origins of `seal.revocation.origins` or `seal.timestamp.services`: a text that is not a URL lists nothing.
pub fn parse_listed(texts: &[String]) -> Vec<Url> {
    texts.iter().filter_map(|text| Url::parse(text).ok()).collect()
}

/// The method of one hop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// What a redirect answer leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hop {
    /// The next hop: its URL and method; with `Get` after a `Post` the body is dropped.
    Next { url: Url, method: Method },
    /// The location is not readable, or names an origin that is not listed: no request is made.
    Refused,
}

/// The next hop after a redirect `status` with `location`, from `url` asked with `method`. The location is read
/// relative to `url`; the hop is made only when its origin is listed.
pub fn after_redirect(origins: &[Url], url: &Url, method: Method, status: u16, location: &str) -> Hop {
    let Ok(next) = url.join(location) else { return Hop::Refused };
    if !listed(origins, &next) {
        return Hop::Refused;
    }
    let method = if matches!(status, 301 | 302 | 303) && method == Method::Post { Method::Get } else { method };
    Hop::Next { url: next, method }
}
