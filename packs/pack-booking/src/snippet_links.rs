// PORTED FROM crates/oneiron/src/booking/conversion.rs lines 1 to 190 @ fc850abbb26
//! Linked times a host may paste anywhere: each a concrete offered slot with its wall time in the visitor's zone and
//! in UTC, linking to the public page with a closed query. A link is a hint, never a booking: the confirm solves again.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::civil_time::{CivilWall, WallTime};
use crate::refusal::BookingRefusal;
use crate::solver::SlotMask;

/// A linked time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetLink {
    pub label: String,
    pub href: String,
}

/// What a link's query names: a hint the public page may preselect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetSelection {
    pub event_type: String,
    pub start_utc: u64,
    pub end_utc: u64,
    pub visitor_tz: String,
}

fn surface(detail: &str) -> BookingRefusal {
    BookingRefusal::Surface(detail.to_owned())
}

fn wall_text(wall: &WallTime) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}", wall.year, wall.month, wall.day, wall.hour, wall.minute)
}

/// Links for the chosen starts of a visitor's mask. `max_links` is `booking.public.slots_page_size`;
/// `public_page_url` is the host's public face for the page whose token is `page_token`.
///
/// # Errors
/// `Surface` for an empty, repeated or oversized selection, a start not offered, a bad page address or an
/// unknown zone (never read as UTC).
pub fn snippet_links(
    mask: &SlotMask,
    selected_start_utc: &[u64],
    visitor_tz: &str,
    page_token: &str,
    public_page_url: &str,
    max_links: usize,
    zones: &dyn CivilWall,
) -> Result<Vec<SnippetLink>, BookingRefusal> {
    let offered: BTreeMap<u64, u64> = mask.slots.iter().rev().map(|slot| (slot.start_utc, slot.end_utc)).collect();
    let distinct: std::collections::BTreeSet<u64> = selected_start_utc.iter().copied().collect();
    if selected_start_utc.is_empty()
        || selected_start_utc.len() > mask.slots.len().min(max_links)
        || distinct.len() != selected_start_utc.len()
    {
        return Err(surface("invalid booking snippet selection"));
    }
    if !valid_public_page_url(public_page_url, page_token) || mask.event_type.trim().is_empty() {
        return Err(surface("invalid public-face booking URL or hint"));
    }
    // Checked even for an empty mask: an unknown zone never silently becomes UTC.
    zones.civil(mask.window_start_utc, visitor_tz).map_err(|_| surface("invalid booking snippet timezone"))?;
    selected_start_utc
        .iter()
        .map(|start| {
            let end = *offered.get(start).ok_or_else(|| surface("snippet time is not an offered slot"))?;
            let wall = zones.civil(*start, visitor_tz).map_err(|_| surface("invalid booking snippet timezone"))?;
            let utc = zones.civil(*start, "UTC").map_err(|_| surface("invalid booking snippet instant"))?;
            Ok(SnippetLink {
                label: format!("{} {visitor_tz} ({} UTC)", wall_text(&wall), wall_text(&utc)),
                href: format!(
                    "{public_page_url}?event_type={}&start_utc={start}&end_utc={end}&visitor_tz={}",
                    encode_component(&mask.event_type),
                    encode_component(visitor_tz),
                ),
            })
        })
        .collect()
}

/// The selection a link names, when the link is this page's and its query is exactly the closed form.
#[must_use]
pub fn snippet_selection_from_url(href: &str, page_token: &str, zones: &dyn CivilWall) -> Option<SnippetSelection> {
    let (page_url, query) = href.split_once('?')?;
    if !valid_public_page_url(page_url, page_token) {
        return None;
    }
    parse_snippet_query(query, zones)
}

/// The one closed parser of a link's query: four fields in order, each once, canonical percent-encoding, a
/// non-blank event type, `start < end`, and a zone the tables know. A query of any length parses.
#[must_use]
pub fn parse_snippet_query(query: &str, zones: &dyn CivilWall) -> Option<SnippetSelection> {
    let mut parts = query.split('&');
    let event_type = decode_component(parts.next()?.strip_prefix("event_type=")?)?;
    let start_utc = parts.next()?.strip_prefix("start_utc=")?.parse().ok()?;
    let end_utc = parts.next()?.strip_prefix("end_utc=")?.parse().ok()?;
    let visitor_tz = decode_component(parts.next()?.strip_prefix("visitor_tz=")?)?;
    if parts.next().is_some() || event_type.trim().is_empty() || start_utc >= end_utc || zones.civil(start_utc, &visitor_tz).is_err() {
        return None;
    }
    Some(SnippetSelection { event_type, start_utc, end_utc, visitor_tz })
}

/// An `https` address on a dotted host whose last path segment is the page token, not under the vault's own
/// `public/booking/` route. The token has today's shape: `bkp_` and 32 lowercase hex digits.
#[must_use]
pub fn valid_public_page_url(url: &str, page_token: &str) -> bool {
    let Some(hex) = page_token.strip_prefix("bkp_") else {
        return false;
    };
    if !core_pack_api::base::hex::is_lower_hex(hex, Some(32)) {
        return false;
    }
    url.strip_prefix("https://").and_then(|rest| rest.split_once('/')).is_some_and(|(host, path)| {
        !host.is_empty()
            && host.contains('.')
            && host.split('.').all(|label| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'))
            && path.rsplit('/').next() == Some(page_token)
            && !path.starts_with('/')
            && !path.starts_with("public/booking/")
            && path.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-'))
    })
}

/// Percent-encodes every byte but the unreserved ones, in upper-case hex.
#[must_use]
pub fn encode_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// The inverse of [`encode_component`], for its own output only: any other spelling is refused.
#[must_use]
pub fn decode_component(value: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut input = value.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let pair = [input.next()?, input.next()?];
            decoded.push(u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    let decoded = String::from_utf8(decoded).ok()?;
    (encode_component(&decoded) == value).then_some(decoded)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::civil_time::test_zones::TestZones;
    use crate::solver::RankedSlot;

    /// A page token of today's shape, made from a seed that says it is a test's: no literal in this file is
    /// shaped like a link someone could hold.
    fn token() -> String {
        let seed = core_pack_api::base::fingerprint::Id::of(crate::purposes::REF, &[b"stand-in-page-token-0001"]);
        format!("bkp_{}", &seed.to_hex()[..32])
    }

    fn url_at(face: &str) -> String {
        format!("{face}{}", token())
    }

    fn url() -> String {
        url_at("https://book.example.com/p/")
    }

    fn mask() -> SlotMask {
        SlotMask {
            event_type: "intro call".to_owned(),
            window_start_utc: 0,
            window_end_utc: 86_400,
            slots: vec![RankedSlot { start_utc: 32_400, end_utc: 34_200, rank: 1.0 }],
            flex_used: false,
            full_days: Vec::new(),
        }
    }

    #[test]
    fn a_link_names_the_offered_slot_in_both_zones_and_parses_back_to_it() {
        let links = snippet_links(&mask(), &[32_400], "Test/Plus9", &token(), &url(), 128, &TestZones).unwrap();
        assert_eq!(links[0].label, "1970-01-01 18:00 Test/Plus9 (1970-01-01 09:00 UTC)");
        let selection = snippet_selection_from_url(&links[0].href, &token(), &TestZones).unwrap();
        assert_eq!(selection, SnippetSelection { event_type: "intro call".to_owned(), start_utc: 32_400, end_utc: 34_200, visitor_tz: "Test/Plus9".to_owned() });
    }

    #[test]
    fn a_selection_off_the_mask_repeated_or_over_the_page_size_is_refused() {
        let (token, url) = (token(), url());
        assert!(snippet_links(&mask(), &[0], "UTC", &token, &url, 128, &TestZones).is_err());
        assert!(snippet_links(&mask(), &[32_400, 32_400], "UTC", &token, &url, 128, &TestZones).is_err());
        assert!(snippet_links(&mask(), &[32_400], "UTC", &token, &url, 0, &TestZones).is_err());
        assert!(snippet_links(&mask(), &[32_400], "Nowhere/Else", &token, &url, 128, &TestZones).is_err());
    }

    #[test]
    fn only_the_pages_own_https_face_is_a_public_page_address() {
        let token = token();
        assert!(valid_public_page_url(&url(), &token));
        assert!(!valid_public_page_url(&url_at("http://book.example.com/p/"), &token));
        assert!(!valid_public_page_url(&url_at("https://localhost/p/"), &token));
        assert!(!valid_public_page_url(&url_at("https://book.example.com/public/booking/"), &token));
        assert!(!valid_public_page_url(&url(), &token.to_ascii_uppercase().replacen("BKP_", "bkp_", 1)));
    }

    #[test]
    fn the_query_parser_takes_the_closed_form_only() {
        assert!(parse_snippet_query("event_type=intro&start_utc=1&end_utc=2&visitor_tz=UTC", &TestZones).is_some());
        assert!(parse_snippet_query("start_utc=1&event_type=intro&end_utc=2&visitor_tz=UTC", &TestZones).is_none());
        assert!(parse_snippet_query("event_type=intro&start_utc=2&end_utc=2&visitor_tz=UTC", &TestZones).is_none());
        assert!(parse_snippet_query("event_type=intro&start_utc=1&end_utc=2&visitor_tz=UTC&x=1", &TestZones).is_none());
        assert!(parse_snippet_query("event_type=%69ntro&start_utc=1&end_utc=2&visitor_tz=UTC", &TestZones).is_none());
    }

    proptest! {
        #[test]
        fn decoding_inverts_encoding(value in ".{0,40}") {
            prop_assert_eq!(decode_component(&encode_component(&value)), Some(value));
        }
    }
}
