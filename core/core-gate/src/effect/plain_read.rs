//! A plain read of any host under a floor (need G26 of the web pack): a `GET` with no kept login,
//! no header of its own and no body. A declared plain-read operation stays one even at the URL
//! of a provider's paid GET. It leaves under [`RequestShape::a_plain_read_of_any_host_under`], which names a
//! Setting of the pack's own that holds the floor: the destinations no such read reaches.
//!
//! The floor is judged twice for each request, and nobody is connected to before the second time:
//! 1. at the read door the Gate judges the host the request names ([`at_the_door`]);
//! 2. the port that sends it judges every address it would connect to, once the host's name is
//!    resolved ([`PlainRead::outside_the_floor`]): a name that leads into the floor is refused as
//!    the address itself is.
//!
//! No port follows a redirect: a body asks for each hop with a request of its own, judged again.
//!
//! What holds by type: a port is asked for such a read with a [`PlainRead`] and in no other way,
//! the read door alone makes one, and it carries its [`Floor`], which is read whole or not at all.

use super::broker;
use super::rows::RequestFrame;
use super::words::{DESTINATION_REFUSED, READ_NOT_A_READ};
use crate::Gate;
use crate::tables::{requests_for_broker, value_at_vault};
use core_base::register::{Name, Refusal};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::Value;
use core_pack_api::PortCall;
use core_secret::broker::{Classified, OutsideRequest, classify_for, plain_path};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// The destinations no plain read reaches, as the Setting a pack's row names lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Floor {
    key: Name,
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    /// A host's name ([`host_name`]): it holds itself and every name under it.
    Host(String),
    /// The addresses whose first `bits` bits are those of `address`.
    Network { address: IpAddr, bits: u32 },
}

impl Floor {
    /// The floor the value of the Setting `key` states: a list of texts, each a host's name, an
    /// address, or a network (`address/bits`). Refused when one entry does not read: nobody can say
    /// what it was meant to hold, so no destination is known to be outside the floor.
    pub fn read(key: &Name, value: &Value) -> Result<Floor, Refusal> {
        let unread = |what: &str| {
            let why = format!("the floor {key} does not read ({what}): no plain read leaves");
            Refusal::new(DESTINATION_REFUSED, why)
        };
        let mut entries = Vec::new();
        for entry in value.as_list().ok_or_else(|| unread("it is no list"))? {
            let text = entry
                .as_text()
                .ok_or_else(|| unread("an entry is no text"))?;
            entries.push(Entry::read(text.trim()).ok_or_else(|| unread(text))?);
        }
        Ok(Floor {
            key: key.clone(),
            entries,
        })
    }

    /// Whether the floor holds `host`: an address (an IPv6 one without brackets), or a host's name.
    pub fn holds(&self, host: &str) -> bool {
        match (host.parse(), host_name(host)) {
            (Ok(address), _) => self.holds_address(address),
            (Err(_), Some(name)) => self.entries.iter().any(|entry| entry.holds_name(&name)),
            // No address and no name: nobody can say where it leads.
            (Err(_), None) => true,
        }
    }

    /// Whether the floor holds `address`.
    pub fn holds_address(&self, address: IpAddr) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.holds_address(address))
    }
}

impl Entry {
    fn read(text: &str) -> Option<Entry> {
        let (address, bits) = match text.split_once('/') {
            Some((address, bits)) => (address, Some(bits)),
            None => (text, None),
        };
        match (address.parse::<IpAddr>(), bits) {
            (Ok(address), bits) => {
                let width = match address {
                    IpAddr::V4(_) => 32,
                    IpAddr::V6(_) => 128,
                };
                let bits = bits.map_or(Some(width), |bits| bits.parse().ok())?;
                (bits <= width).then_some(Entry::Network { address, bits })
            }
            (Err(_), None) => host_name(text).map(Entry::Host),
            (Err(_), Some(_)) => None,
        }
    }

    fn holds_name(&self, name: &str) -> bool {
        let Entry::Host(held) = self else {
            return false;
        };
        let under = name.strip_suffix(held.as_str());
        under.is_some_and(|head| head.is_empty() || head.ends_with('.'))
    }

    fn holds_address(&self, asked: IpAddr) -> bool {
        let Entry::Network { address, bits } = self else {
            return false;
        };
        let bits = *bits;
        match (*address, asked) {
            (IpAddr::V4(net), IpAddr::V4(asked_v4)) => {
                prefix_matches(u32::from(net).into(), u32::from(asked_v4).into(), 32, bits)
            }
            (IpAddr::V6(net), IpAddr::V6(asked_v6)) => {
                prefix_matches(u128::from(net), u128::from(asked_v6), 128, bits)
                    || (bits == 128
                        && embedded_v4s(net)
                            .iter()
                            .any(|n| embedded_v4s(asked_v6).iter().any(|a| a == n)))
            }
            (IpAddr::V4(net), IpAddr::V6(asked_v6)) => embedded_v4s(asked_v6)
                .into_iter()
                .any(|v4| prefix_matches(u32::from(net).into(), u32::from(v4).into(), 32, bits)),
            (IpAddr::V6(net), IpAddr::V4(asked_v4)) => {
                bits == 128 && embedded_v4s(net).contains(&asked_v4)
            }
        }
    }
}

fn prefix_matches(net: u128, asked: u128, width: u32, bits: u32) -> bool {
    if bits == 0 {
        return true;
    }
    let shift = width - bits;
    (net >> shift) == (asked >> shift)
}

/// Embedded IPv4 addresses carried inside IPv6 transition prefixes:
/// - `::ffff:0:0/96` (IPv4-mapped, RFC 4291)
/// - `::ffff:0:0:0/96` (IPv4-translated / SIIT, RFC 2765)
/// - `64:ff9b::/96` (Well-Known NAT64, RFC 6052)
/// - `64:ff9b:1::/48` (Local-Use NAT64, RFC 8215 — RFC 6052 `/48`, `/56`, `/64`, `/96` and
///   contiguous mid)
/// - `2002::/16` (6to4, RFC 3056)
/// - `::/96` excluding `::` and `::1` (deprecated IPv4-compatible, RFC 4291)
/// - `2001:0000::/32` (Teredo, RFC 4380 — server and inverted client IPv4)
fn embedded_v4s(v6: Ipv6Addr) -> Vec<Ipv4Addr> {
    let bits = u128::from(v6);
    let mut out = Vec::new();
    let top96 = bits >> 32;
    if matches!(
        top96,
        0xffff | 0xffff_0000 | 0x0064_ff9b_0000_0000_0000_0000
    ) {
        out.push(Ipv4Addr::from((bits & 0xffff_ffff) as u32));
    } else if (bits >> 80) == 0x0064_ff9b_0001 {
        let mut push_unique = |raw: u32| {
            let addr = Ipv4Addr::from(raw);
            if !out.contains(&addr) {
                out.push(addr);
            }
        };
        let low = (bits & 0xffff_ffff) as u32;
        if low != 0 || ((bits >> 32) & 0xffff_ffff_ffff) == 0 {
            push_unique(low);
        }
        let mid = ((bits >> 48) & 0xffff_ffff) as u32;
        if mid != 0 {
            push_unique(mid);
        }
        if ((bits >> 56) & 0xff) == 0 {
            for raw in [
                ((((bits >> 64) & 0xffff) << 16) | ((bits >> 40) & 0xffff)) as u32,
                ((((bits >> 64) & 0xff) << 24) | ((bits >> 32) & 0x00ff_ffff)) as u32,
                ((bits >> 24) & 0xffff_ffff) as u32,
            ] {
                if raw != 0 {
                    push_unique(raw);
                }
            }
        }
    } else if (bits >> 112) == 0x2002 {
        out.push(Ipv4Addr::from(((bits >> 80) & 0xffff_ffff) as u32));
    } else if top96 == 0 && (bits & 0xffff_ffff) > 1 {
        out.push(Ipv4Addr::from((bits & 0xffff_ffff) as u32));
    } else if (bits >> 96) == 0x2001_0000 {
        out.push(Ipv4Addr::from(((bits >> 64) & 0xffff_ffff) as u32));
        out.push(Ipv4Addr::from(!(bits as u32)));
    }
    out
}

/// A host's name as it is compared and resolved: in lower case, without its last dot. `None`: a
/// text that is no host's name. One whose last label is a number is none: a resolver may read it as
/// an address in another spelling (`127.1`, `0x7f000001`).
fn host_name(text: &str) -> Option<String> {
    let name = text.strip_suffix('.').unwrap_or(text).to_ascii_lowercase();
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
    let label = |label: &str| !label.is_empty() && label.bytes().all(plain);
    let last = name.rsplit('.').next().unwrap_or_default();
    let number = match last.strip_prefix("0x") {
        Some(hex) => hex.bytes().all(|byte| byte.is_ascii_hexdigit()),
        None => last.bytes().all(|byte| byte.is_ascii_digit()),
    };
    (name.len() <= 253 && name.split('.').all(label) && !number).then_some(name)
}

/// The host and the port the destination of a request frame names: a name or an IPv4 address, or an
/// IPv6 address in brackets, each with a port or none. `None`: it is no destination.
fn destination(text: &str) -> Option<(String, Option<u16>)> {
    if let Ok(address) = text.parse::<SocketAddr>() {
        return Some((address.ip().to_string(), Some(address.port())));
    }
    if let Some(bracketed) = text.strip_prefix('[') {
        let address: Ipv6Addr = bracketed.strip_suffix(']')?.parse().ok()?;
        return Some((address.to_string(), None));
    }
    if let Ok(address) = text.parse::<Ipv4Addr>() {
        return Some((address.to_string(), None));
    }
    let (name, port) = match text.split_once(':') {
        Some((name, port)) if port.starts_with(|c: char| c.is_ascii_digit()) => {
            (name, Some(port.parse().ok()?))
        }
        Some(_) => return None,
        None => (text, None),
    };
    Some((host_name(name)?, port))
}

/// A plain read of any host, as the Gate's read door let it through: where it goes, and the floor
/// every address it would connect to is judged by.
#[derive(Clone, Debug)]
pub struct PlainRead {
    host: String,
    port: Option<u16>,
    in_the_clear: bool,
    floor: Floor,
}

impl PlainRead {
    /// The host alone: an address (an IPv6 one without brackets), or the name a resolver is asked
    /// for and the far side's certificate is checked against.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port the read's address names, else the one of its scheme.
    pub fn port(&self) -> u16 {
        self.port
            .unwrap_or(if self.in_the_clear { 80 } else { 443 })
    }

    /// True when the read's address says `http`. False: it leaves over TLS and in no other way, but
    /// to a host whose way the port's opener states itself.
    pub fn in_the_clear(&self) -> bool {
        self.in_the_clear
    }

    /// The addresses the read would connect to, once the floor holds none of them. One it holds
    /// refuses the read whole: a name that leads into the floor and beside it is not followed at
    /// all. The refusal names no address: where a name leads inside is not the body's to learn.
    pub fn outside_the_floor(
        &self,
        addresses: Vec<SocketAddr>,
    ) -> Result<Vec<SocketAddr>, Refusal> {
        match addresses
            .iter()
            .any(|address| self.floor.holds_address(address.ip()))
        {
            true => Err(self.refused("leads into")),
            false => Ok(addresses),
        }
    }

    fn refused(&self, how: &str) -> Refusal {
        let (host, floor) = (&self.host, &self.floor.key);
        let why = format!("the destination {host} {how} the floor {floor}: nothing was sent to it");
        Refusal::new(DESTINATION_REFUSED, why)
    }
}

/// At the read door: a plain read under the sending pack's any-host row. Named rows take
/// precedence unless the operation is declared plain-only and matches a paid GET. `None`:
/// the broker must sort this request ([`broker::sorted_at_the_read_door`]).
pub(super) fn at_the_door(
    gate: &Gate,
    verb: &Name,
    call: &PortCall,
    request: &[u8],
) -> Result<Option<PlainRead>, Refusal> {
    let Some(pack) = gate.tables.verbs.owner_of(verb) else {
        return Ok(None);
    };
    let rows = requests_for_broker(&gate.tables, pack)
        .into_iter()
        .flat_map(|table| &table.shapes);
    let mut floors = rows.filter_map(RequestShape::floor_of_any_host);
    let key = floors.find_map(|key| broker::own_key(pack, key));
    let plain_only = gate.compiled.iter().any(|d| {
        d.name == *pack
            && d.plain_reads
                .iter()
                .any(|(port, op)| *port == call.port && *op == call.operation)
    });
    let not_a_read = |why: &str| Err(Refusal::new(READ_NOT_A_READ, format!("{verb}: {why}")));
    let (Some(key), Some(frame)) = (key, RequestFrame::read(request)) else {
        if plain_only {
            return not_a_read("a plain read needs a floor and a request frame");
        }
        return Ok(None);
    };
    let view = gate.store.snapshot();
    let named = broker::table_of_pack(&gate.tables, &view, Some(pack));
    let asked = broker::asked_of(&frame);
    let login = frame.login.as_ref().map(|login| &login.destination);
    let covered = |class| match class {
        Classified::Unlisted => false,
        Classified::Listed(RequestClass::Pay) if plain_only => false,
        Classified::Listed(_) => true,
    };
    if covered(classify_for(&named, &asked, login)) {
        if plain_only {
            return not_a_read("a named row covers this request, not a plain read");
        }
        return Ok(None);
    }
    let bare = frame.headers.is_empty() && frame.body.is_empty() && frame.look_up.is_none();
    if frame.method != "GET" || frame.login.is_some() || !bare {
        return not_a_read(
            "the row of any host covers a GET \
             alone, with no kept login, no header of its own, no body and no look-up",
        );
    }
    let Some((host, port)) = destination(&frame.host) else {
        let why = "the destination is no host's name and no address: no floor can judge it";
        return Err(Refusal::new(DESTINATION_REFUSED, why));
    };
    // Apply the same rule to the canonical host so another spelling cannot evade a named row.
    let asked = OutsideRequest {
        host: host.clone(),
        ..asked
    };
    let at_a_named_host = named
        .shapes
        .iter()
        .any(|row| row.host.eq_ignore_ascii_case(&host));
    if at_a_named_host && (covered(classify_for(&named, &asked, None)) || !plain_path(&asked.path))
    {
        return not_a_read(
            "a row of the pack's table names the host, and sorts no such read there",
        );
    }
    let value = value_at_vault(&view, &gate.tables.keys, &key).unwrap_or(Value::Absent);
    let read = PlainRead {
        host,
        port,
        in_the_clear: call.in_the_clear,
        floor: Floor::read(&key, &value)?,
    };
    match read.floor.holds(&read.host) {
        true => Err(read.refused("is in")),
        false => Ok(Some(read)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_of(entries: &[&str]) -> Floor {
        let key = Name::new("pages.floor");
        let value = Value::List(
            entries
                .iter()
                .map(|entry| Value::Text((*entry).to_string()))
                .collect(),
        );
        Floor::read(&key, &value).expect("floor reads")
    }

    #[test]
    fn plain_read_accepts_ipv6_mapped_cidrs_and_blocks_transition_prefixes() {
        // Entry::read validates IPv6 CIDRs against 128-bit width, accepting ::ffff:0:0/96 and
        // 64:ff9b::/96 (and rejecting out-of-range prefix lengths).
        assert!(Entry::read("::ffff:0:0/96").is_some());
        assert!(Entry::read("64:ff9b::/96").is_some());
        assert!(Entry::read("::ffff:0:0/128").is_some());
        assert!(Entry::read("::ffff:0:0/129").is_none());
        assert!(Entry::read("127.0.0.0/33").is_none());

        let mapped_floor = floor_of(&["::ffff:0:0/96", "64:ff9b::/96"]);
        for blocked in [
            "::ffff:127.0.0.1",
            "::ffff:93.184.216.34",
            "64:ff9b::127.0.0.1",
            "64:ff9b::93.184.216.34",
        ] {
            assert!(
                mapped_floor.holds(blocked),
                "mapped/NAT64 floor must hold {blocked}"
            );
        }
        assert!(
            !mapped_floor.holds("2606:2800:220:1:248:1893:25c8:1946"),
            "global IPv6 outside mapped/NAT64 prefixes stays allowed"
        );

        // IPv4 private-range floors must block every IPv6 transition prefix embedding those IPv4s.
        let v4_floor = floor_of(&["127.0.0.0/8", "10.0.0.0/8", "169.254.0.0/16"]);
        for blocked in [
            // IPv4-mapped (::ffff:0:0/96)
            "::ffff:127.0.0.1",
            // IPv4-translated / SIIT (::ffff:0:0:0/96)
            "::ffff:0:127.0.0.1",
            "::ffff:0:169.254.169.254",
            // Well-Known NAT64 (64:ff9b::/96)
            "64:ff9b::127.0.0.1",
            "64:ff9b::10.0.0.1",
            // Local-Use NAT64 (64:ff9b:1::/48 — low 32 bits, contiguous mid, and RFC 6052 /48)
            "64:ff9b:1::127.0.0.1",
            "64:ff9b:1:7f00:0001::",
            "64:ff9b:1:a9fe:00a9:fe00::",
            // 6to4 (2002::/16)
            "2002:7f00:0001::1",
            "2002:a9fe:a9fe::1",
            // Deprecated IPv4-compatible (::/96 excluding :: and ::1)
            "::127.0.0.1",
            "::10.0.0.1",
            // Teredo (2001:0000::/32 — server IPv4 and bitwise-inverted client IPv4)
            "2001:0:7f00:0001::",
            "2001:0:5db8:d822::80ff:fffe",
        ] {
            assert!(
                v4_floor.holds(blocked),
                "IPv4 private floor must block transition address {blocked}"
            );
        }

        // Public IPv4s inside transition prefixes are not falsely held by private IPv4 floors.
        for allowed in [
            "::ffff:93.184.216.34",
            "::ffff:0:93.184.216.34",
            "64:ff9b::93.184.216.34",
            "2002:5db8:d822::1",
            "::93.184.216.34",
            "2001:0:5db8:d822::a247:27dd",
        ] {
            assert!(
                !v4_floor.holds(allowed),
                "public transition address {allowed} should not match private IPv4 floor"
            );
        }

        // :: and ::1 are excluded from ::/96 IPv4-compatible extraction so 0.0.0.0/8 does not
        // misclassify them, while ::0.0.0.2 is extracted as 0.0.0.2.
        assert!(embedded_v4s(Ipv6Addr::UNSPECIFIED).is_empty());
        assert!(embedded_v4s(Ipv6Addr::LOCALHOST).is_empty());
        let zero_floor = floor_of(&["0.0.0.0/8"]);
        assert!(!zero_floor.holds("::"));
        assert!(!zero_floor.holds("::1"));
        assert!(zero_floor.holds("::0.0.0.2"));
    }

    #[test]
    fn rfc8215_local_nat64_extracts_all_rfc6052_lengths_without_spurious_zero() {
        let floor = floor_of(&["127.0.0.0/8", "10.0.0.0/8", "169.254.0.0/16", "0.0.0.0/8"]);

        for blocked in [
            // RFC 6052 /64 under 64:ff9b:1::/48
            "64:ff9b:1:1234:7f:0:100:0",
            "64:ff9b:1:1234:a9:fea9:fe00:0",
            "64:ff9b:1:1234:a:0:100:0",
            // RFC 6052 /56 under 64:ff9b:1::/48
            "64:ff9b:1:127f:0:1:100:1",
            "64:ff9b:1:127f:0:1::",
            // RFC 6052 /48 under 64:ff9b:1::/48
            "64:ff9b:1:7f00:0:100::",
            // RFC 6052 /96 under 64:ff9b:1::/48 (including 0.0.0.0 at 64:ff9b:1::)
            "64:ff9b:1::7f00:1",
            "64:ff9b:1::",
        ] {
            assert!(floor.holds(blocked), "RFC 8215 floor must hold {blocked}");
        }

        // Public RFC 6052 /48, /56, and /64 destinations (93.184.216.34 / 93.184.216.0) must not
        // be falsely blocked even when 0.0.0.0/8 is on the floor.
        for allowed in [
            "64:ff9b:1:5db8:d8:2200::",
            "64:ff9b:1:125d:b8:d822::",
            "64:ff9b:1:1234:5d:b8d8:2200:0",
            "64:ff9b:1:1234:5d:b8d8::",
        ] {
            assert!(
                !floor.holds(allowed),
                "public RFC 8215 destination {allowed} must not match 0.0.0.0/8 or private floor"
            );
            let extracted = embedded_v4s(allowed.parse().expect("valid IPv6"));
            assert!(
                !extracted.contains(&Ipv4Addr::UNSPECIFIED),
                "zero-suffix RFC 8215 address {allowed} must not inject spurious 0.0.0.0"
            );
        }

        assert_eq!(
            embedded_v4s("64:ff9b:1::".parse().expect("valid IPv6")),
            vec![Ipv4Addr::UNSPECIFIED]
        );
        for (addr, expected) in [
            ("64:ff9b:1:5db8:d8:2200::", Ipv4Addr::new(93, 184, 216, 34)),
            ("64:ff9b:1:125d:b8:d822::", Ipv4Addr::new(93, 184, 216, 34)),
            (
                "64:ff9b:1:1234:5d:b8d8:2200:0",
                Ipv4Addr::new(93, 184, 216, 34),
            ),
        ] {
            let extracted = embedded_v4s(addr.parse().expect("valid IPv6"));
            assert!(
                extracted.contains(&expected),
                "{addr} must extract {expected}, got {extracted:?}"
            );
        }

        // Single-address /48 floor must match itself and its embedded 127.0.0.1, never 0.0.0.0 or
        // unrelated public /48 destinations.
        let single_48_floor = floor_of(&["64:ff9b:1:7f00:0:100::"]);
        assert!(single_48_floor.holds("64:ff9b:1:7f00:0:100::"));
        assert!(single_48_floor.holds("127.0.0.1"));
        assert!(!single_48_floor.holds("0.0.0.0"));
        assert!(!single_48_floor.holds("::ffff:0.0.0.0"));
        assert!(!single_48_floor.holds("64:ff9b:1:5db8:d8:2200::"));
    }
}
