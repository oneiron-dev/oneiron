// PORTED FROM crates/oneiron/src/campaign/one_click_unsubscribe.rs @ fc850abbb26
//! The form of the one-click link a bulk campaign email carries (RFC 8058):
//! `<origin>/unsubscribe/one-click/<campaign hex>/<person hex>/<mac hex>`. The origin is the serving host's public
//! https base; its longest form is `crm.unsubscribe.origin_max_bytes` (512 today), so the whole link stays well
//! under a header's 998 bytes. The key and the mac are the vault's (a Secret, need G24) and not here.

/// The path every one-click link sits under, at the host's public origin.
pub const ONE_CLICK_UNSUBSCRIBE_PATH: &str = "/unsubscribe/one-click";

/// The origin as a link base: `https://`, a host and an optional decimal port, and nothing after them: no path
/// (the door sits at the root, so a link on a path would never reach it), query, fragment, credentials, white
/// space or header-breaking character. Surrounding white space and trailing slashes are dropped first.
pub fn link_origin(origin: &str, origin_max_bytes: usize) -> Result<String, &'static str> {
    let origin = origin.trim().trim_end_matches('/');
    let authority = origin.strip_prefix("https://").unwrap_or_default();
    let usable = origin.len() <= origin_max_bytes
        && is_host_and_port(authority)
        && origin.bytes().all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'?' | b'#' | b'<' | b'>' | b',' | b'"'));
    if usable { Ok(origin.to_owned()) } else { Err("a one-click unsubscribe origin must be an https base URL") }
}

/// Whether `authority` is a host, or a host and a decimal port, and nothing else: no path, credentials or empty
/// part. An IPv6 host sits in brackets.
pub fn is_host_and_port(authority: &str) -> bool {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (authority, None),
    };
    let host_usable = match host.strip_prefix('[') {
        Some(bracketed) => bracketed.strip_suffix(']').is_some_and(|ip| {
            !ip.is_empty() && ip.bytes().all(|byte| byte.is_ascii_hexdigit() || matches!(byte, b':' | b'.'))
        }),
        None => !host.is_empty() && !host.contains([':', '/', '@', '[', ']']),
    };
    host_usable && port.is_none_or(|port| port.bytes().all(|byte| byte.is_ascii_digit()) && port.parse::<u16>().is_ok())
}

/// The link for one member of one campaign, from a checked origin and the three parts as hex.
pub fn one_click_link(origin: &str, campaign_hex: &str, person_hex: &str, mac_hex: &str) -> String {
    format!("{origin}{ONE_CLICK_UNSUBSCRIBE_PATH}/{campaign_hex}/{person_hex}/{mac_hex}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn an_origin_is_an_https_host_and_port_and_nothing_after() {
        assert_eq!(link_origin(" https://example.com:8443/ ", 512), Ok("https://example.com:8443".into()));
        assert_eq!(link_origin("https://[::1]:443", 512), Ok("https://[::1]:443".into()));
        for bad in [
            "http://example.com",
            "https://",
            "https://example.com/path",
            "https://user@example.com",
            "https://example.com:99999",
            "https://example.com:8x",
            "https://example.com?q",
            "https://exa mple.com",
            "https://[]",
            "https://[zz]",
        ] {
            assert!(link_origin(bad, 512).is_err(), "{bad}");
        }
        let long = format!("https://{}.example.com", "a".repeat(500));
        assert!(link_origin(&long, 512).is_err());
        assert!(link_origin(&long, 1024).is_ok());
        assert_eq!(one_click_link("https://example.com", "ab", "cd", "ef"), "https://example.com/unsubscribe/one-click/ab/cd/ef");
    }

    proptest! {
        #[test]
        fn a_taken_origin_is_within_its_bound_and_holds_no_header_breaking_byte(origin in "https://[ -~]{0,40}", max in 8usize..64) {
            if let Ok(taken) = link_origin(&origin, max) {
                prop_assert!(taken.len() <= max);
                prop_assert!(!taken.bytes().any(|b| matches!(b, b'?' | b'#' | b'<' | b'>' | b',' | b'"' | b' ')));
                prop_assert!(!taken["https://".len()..].contains('/'));
            }
        }
    }
}
