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
        match (address.parse(), bits) {
            (Ok(address), bits) => {
                let (_, width) = bits_of(address);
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
        let ((net, width), (asked, its_width)) = (bits_of(*address), bits_of(asked));
        let head = |all: u128| all.checked_shr(width - bits).unwrap_or(0);
        width == its_width && head(net) == head(asked)
    }
}

/// An address as a number, and how many bits it has. An IPv6 address that carries an IPv4 address
/// (IPv4-mapped, `::ffff:0:0/96`, or NAT64, `64:ff9b::/96`) is that IPv4 address: a connection to
/// it ends there.
fn bits_of(address: IpAddr) -> (u128, u32) {
    let bits = match address {
        IpAddr::V4(v4) => return (u32::from(v4).into(), 32),
        IpAddr::V6(v6) => u128::from(v6),
    };
    match bits >> 32 {
        0xffff | 0x0064_ff9b_0000_0000_0000_0000 => (bits & 0xffff_ffff, 32),
        _ => (bits, 128),
    }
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
