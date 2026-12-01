// PORTED FROM crates/oneiron-browser/src/session/trail.rs:73-79 @ fc850abbb26
//! A page's address read for its origin: the one parse of an address in this crate (the payment page rule of
//! `effect_class` reads its path through it too).

/// The longest address this crate parses, in bytes: the longest address a browser engine takes (2 MiB). An address
/// comes from the page.
pub const ADDRESS_BYTES_CEILING: usize = 2 * 1024 * 1024;

/// An address longer than [`ADDRESS_BYTES_CEILING`]: it is not parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressTooLong {
    pub bytes: usize,
    pub ceiling: usize,
}

/// The address parsed, or none when it does not parse.
pub fn parse_address(address: &str) -> Result<Option<url::Url>, AddressTooLong> {
    if address.len() > ADDRESS_BYTES_CEILING {
        return Err(AddressTooLong { bytes: address.len(), ceiling: ADDRESS_BYTES_CEILING });
    }
    Ok(url::Url::parse(address).ok())
}

/// The origin (scheme, host and port) of `address`; none for a page with no such origin (`about:blank`, `data:`) or
/// an address that does not parse.
pub fn origin_of(address: &str) -> Result<Option<String>, AddressTooLong> {
    Ok(parse_address(address)?.and_then(|url| {
        let origin = url.origin();
        origin.is_tuple().then(|| origin.ascii_serialization())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_scheme_host_and_port_and_an_opaque_page_has_none() {
        let origin = |a: &str| origin_of(a).expect("within the ceiling");
        assert_eq!(origin("https://Shop.Example.com:443/pay?x=1").as_deref(), Some("https://shop.example.com"));
        assert_eq!(origin("http://example.com:8080/a").as_deref(), Some("http://example.com:8080"));
        assert_eq!(origin("about:blank"), None);
        assert_eq!(origin("data:text/html,hi"), None);
        assert_eq!(origin("not an address"), None);
        let long = format!("https://example.com/{}", "a".repeat(ADDRESS_BYTES_CEILING));
        assert_eq!(origin_of(&long), Err(AddressTooLong { bytes: long.len(), ceiling: ADDRESS_BYTES_CEILING }));
    }
}
