//! The rules of a web address and of a redirect, pure: values in, values out.
//!
//! PORTED FROM old `crates/oneiron-web-fetch/src/web_acquisition/url.rs` (the one parse-normalize-validate step,
//! the redaction of a login, the link list), `web_fetch/render.rs` (`parse_web_url`, `redirect_destination`,
//! `redirect_target`), `web_fetch/rungs.rs` (`is_followed_redirect`, `next_hop`) and `web_fetch/context.rs` (the
//! pinned origin). The floor on destinations is judged here on the address a hop names, before it leaves; the
//! broker judges the address a name resolves to (need G26).

use crate::words;
use core_pack_api::base::register::Name;
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::Url;

/// What replaces the login of any address this pack reports.
pub const REDACTED_LOGIN: &str = "REDACTED";

/// Absolute http(s), a host that is not empty, and no login: the only addresses this pack reads.
pub fn is_web_address(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !host.is_empty()) && !has_login(url)
}

/// Whether a parsed address carries a user name or a password.
pub fn has_login(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

/// The one normalization: the fragment goes; the parser's own canonical form stays (no slash, query or IDN rewrite).
pub fn normalize(url: &Url) -> Url {
    let mut normalized = url.clone();
    normalized.set_fragment(None);
    normalized
}

/// The one parse-normalize-validate step behind every address the pack accepts, whoever gave it.
pub fn validated(raw: &str) -> Option<Url> {
    Url::parse(raw).ok().filter(is_web_address).map(|url| normalize(&url))
}

/// A caller's address, read: the word says why it is refused. A login is named before the general check, and every
/// address a word repeats is redacted.
pub fn parse_web_address(raw: &str) -> Result<Url, (Name, String)> {
    let parsed = Url::parse(raw).map_err(|_| (words::NOT_A_WEB_ADDRESS, redact(raw)))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err((words::NOT_A_WEB_ADDRESS, format!("the scheme {} is not http or https", parsed.scheme())));
    }
    if has_login(&parsed) {
        return Err((words::LOGIN_IN_ADDRESS, redact(raw)));
    }
    if !is_web_address(&parsed) {
        return Err((words::NOT_A_WEB_ADDRESS, redact(raw)));
    }
    Ok(normalize(&parsed))
}

/// An address with its login replaced by [`REDACTED_LOGIN`]. Parse first: the spellings the parser still reads as a
/// login (`http:a:b@host`, `http:\\a:b@host`) are redacted on the parsed address; a string it refuses falls back to
/// a scan that fails closed.
pub fn redact(raw: &str) -> String {
    let Ok(parsed) = Url::parse(raw) else { return redact_text(raw) };
    if !has_login(&parsed) {
        return raw.to_string();
    }
    let mut sanitized = parsed;
    if sanitized.set_password(None).is_err() || sanitized.set_username(REDACTED_LOGIN).is_err() {
        return redact_text(raw);
    }
    sanitized.to_string()
}

/// The textual half of [`redact`], for a string the parser refused: it skips the run of `/` and `\` the parser
/// skips; the last `@` of the authority wins (a password may hold one).
pub fn redact_text(raw: &str) -> String {
    let Some(scheme_end) = raw.find(':') else { return raw.to_string() };
    let scheme = &raw[..scheme_end];
    let scheme_shaped = scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !scheme_shaped {
        return raw.to_string();
    }
    let after = &raw[scheme_end + 1..];
    let start = after.find(|c: char| c != '/' && c != '\\').map_or(raw.len(), |offset| scheme_end + 1 + offset);
    let end = raw[start..].find(['/', '\\', '?', '#']).map_or(raw.len(), |offset| start + offset);
    match raw[start..end].rfind('@') {
        Some(offset) => format!("{}{REDACTED_LOGIN}{}", &raw[..start], &raw[start + offset..]),
        None => raw.to_string(),
    }
}

/// A page's links: joined to the base, normalized, web addresses only, sorted by bytes and once each. No count
/// refuses a page: the ceiling on its bytes bounds how many it can hold.
pub fn link_list<I: IntoIterator<Item = S>, S: AsRef<str>>(links: I, base: &Url) -> Vec<String> {
    let mut out = BTreeSet::new();
    for raw in links {
        let Ok(joined) = base.join(raw.as_ref().trim()) else { continue };
        let candidate = normalize(&joined);
        if is_web_address(&candidate) {
            out.insert(candidate.to_string());
        }
    }
    out.into_iter().collect()
}

/// The origin of an address: scheme, host and port (the scheme's default when none is written).
pub fn origin(url: &Url) -> String {
    let port = url.port_or_known_default().map(|p| format!(":{p}")).unwrap_or_default();
    format!("{}://{}{}", url.scheme(), url.host_str().unwrap_or(""), port)
}

/// Whether a status is a redirect the plain read follows: 301, 302, 303, 307 and 308 (the old client's policy).
pub fn is_followed_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Why a hop is not taken. Each ends the page's ladder: no other renderer is sent after the same address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HopRefused {
    /// A redirect with no `Location`: not followed (the old rule); the page is not read.
    NoLocation,
    /// The `Location` does not resolve, or is no web address (another scheme, a login).
    Unsafe(String),
    /// The address is in `web.destinations.floor`.
    Floor(String),
    /// The address leaves the pinned origin.
    OtherSite(String),
    /// More hops than allowed, or an address already reached.
    TooMany(String),
}

impl HopRefused {
    /// The word a hop's refusal ends in.
    pub fn word(&self) -> Name {
        match self {
            HopRefused::NoLocation => words::STATUS_REFUSED,
            HopRefused::Unsafe(_) => words::NOT_A_WEB_ADDRESS,
            HopRefused::Floor(_) => words::DESTINATION_REFUSED,
            HopRefused::OtherSite(_) => words::OTHER_SITE,
            HopRefused::TooMany(_) => words::TOO_MANY_REDIRECTS,
        }
    }
}

/// What a hop is held to: the floor, the pinned origin (a walk's page; `None` for a single page), and the hops left.
#[derive(Clone, Debug)]
pub struct HopRules<'a> {
    pub floor: &'a [String],
    pub pinned_origin: Option<&'a str>,
    pub hops: usize,
}

impl HopRules<'_> {
    /// The first address of a page, admitted before it leaves: the floor first (its word wins over every other),
    /// then the pinned origin.
    pub fn admit(&self, target: &Url) -> Result<(), HopRefused> {
        if in_floor(target, self.floor) {
            return Err(HopRefused::Floor(redact(target.as_str())));
        }
        if let Some(pinned) = self.pinned_origin
            && origin(target) != pinned
        {
            return Err(HopRefused::OtherSite(redact(target.as_str())));
        }
        Ok(())
    }

    /// The next hop of a redirect from `from` whose `Location` is `location`, admitted before it leaves (old FIX
    /// 4734): resolved; judged by the floor whatever login or scheme it carries; then a web address; inside the
    /// pinned origin; within the hops of the page; and new to `chain`, which it joins.
    pub fn next_hop(&self, from: &Url, location: Option<&[u8]>, chain: &mut BTreeSet<String>) -> Result<Url, HopRefused> {
        let location = location.ok_or(HopRefused::NoLocation)?;
        let destination = std::str::from_utf8(location).ok().and_then(|text| from.join(text.trim()).ok()).ok_or_else(|| HopRefused::Unsafe(redact(&String::from_utf8_lossy(location))))?;
        if in_floor(&destination, self.floor) {
            return Err(HopRefused::Floor(redact(destination.as_str())));
        }
        let target = validated(destination.as_str()).ok_or_else(|| HopRefused::Unsafe(redact(destination.as_str())))?;
        self.admit(&target)?;
        if chain.len() > self.hops {
            return Err(HopRefused::TooMany(format!("more than {} redirects", self.hops)));
        }
        if !chain.insert(target.to_string()) {
            return Err(HopRefused::TooMany(format!("a redirect back to {}", redact(target.as_str()))));
        }
        Ok(target)
    }
}

/// Whether an address's host is in the floor. An entry is a host name (matched whole, without case or a last dot),
/// an address, or a network `address/bits`. An address spelt as IPv4-mapped IPv6 or as NAT64 (`64:ff9b::/96`) is
/// judged as the IPv4 address it carries.
pub fn in_floor(url: &Url, floor: &[String]) -> bool {
    let host = match url.host() {
        Some(url::Host::Domain(name)) => Host::Name(name.trim_end_matches('.').to_ascii_lowercase()),
        Some(url::Host::Ipv4(v4)) => Host::Ip(IpAddr::V4(v4)),
        Some(url::Host::Ipv6(v6)) => Host::Ip(carried_ipv4(v6).map_or(IpAddr::V6(v6), IpAddr::V4)),
        None => return false,
    };
    floor.iter().any(|entry| entry_holds(entry, &host))
}

enum Host {
    Name(String),
    Ip(IpAddr),
}

/// The IPv4 address an IPv6 address carries, when it is IPv4-mapped (`::ffff:a.b.c.d`) or NAT64 (`64:ff9b::a.b.c.d`).
pub fn carried_ipv4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = v6.segments();
    let tail = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
    let mapped = s[..5] == [0, 0, 0, 0, 0] && s[5] == 0xffff;
    let nat64 = s[..6] == [0x64, 0xff9b, 0, 0, 0, 0];
    (mapped || nat64).then_some(tail)
}

fn entry_holds(entry: &str, host: &Host) -> bool {
    let entry = entry.trim();
    let (address, bits) = match entry.split_once('/') {
        Some((address, bits)) => (address, bits.parse::<u32>().ok()),
        None => (entry, None),
    };
    match (address.parse::<IpAddr>(), host) {
        (Ok(net), Host::Ip(ip)) => {
            let net = match net {
                IpAddr::V6(v6) => carried_ipv4(v6).map_or(net, IpAddr::V4),
                v4 => v4,
            };
            match (net, ip) {
                (IpAddr::V4(net), IpAddr::V4(ip)) => prefix_holds(u32::from(net) as u128, u32::from(*ip) as u128, bits.unwrap_or(32), 32),
                (IpAddr::V6(net), IpAddr::V6(ip)) => prefix_holds(u128::from(net), u128::from(*ip), bits.unwrap_or(128), 128),
                _ => false,
            }
        }
        (Err(_), Host::Name(name)) => bits.is_none() && entry.trim_end_matches('.').eq_ignore_ascii_case(name),
        _ => false,
    }
}

fn prefix_holds(net: u128, ip: u128, bits: u32, width: u32) -> bool {
    if bits > width {
        return false;
    }
    let shift = width - bits;
    shift >= width || (net >> shift) == (ip >> shift)
}

impl HopRefused {
    /// Whether the refusal ends the page's ladder (an unsafe hop, the floor, another site) or lets the next
    /// renderer try (a redirect with no `Location`, too many redirects: the old transport errors).
    pub fn ends_ladder(&self) -> bool {
        matches!(self, HopRefused::Unsafe(_) | HopRefused::Floor(_) | HopRefused::OtherSite(_))
    }
}
