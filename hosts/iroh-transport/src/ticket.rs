//! A peer ticket: what a machine hands another so that the other can dial it, in one line of text (the join link,
//! a QR code, `--iroh-peer`). It names the machine by its signed [`EndpointBinding`] and gives the addresses the
//! machine is reached at: direct socket addresses and, for a machine behind NAT, the private relay it keeps a home at.

use crate::identity::{BindingFault, EndpointBinding};
use core_machine::MachineId;
use iroh::{EndpointAddr, RelayUrl, TransportAddr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::net::SocketAddr;

/// The beginning of a ticket's text.
pub const TICKET_PREFIX: &str = "oneiron-peer1:";
/// The longest text read as a ticket.
pub const LONGEST_TICKET: usize = 4096;
/// The most direct socket addresses accepted in one ticket (bounds UDP probe fan-out).
pub const MAX_DIRECT_ADDRS: usize = 32;
/// The most relay URLs accepted in one ticket.
pub const MAX_RELAYS: usize = 8;
/// The longest single relay URL accepted in one ticket.
const MAX_RELAY_URL_LEN: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerTicket {
    pub binding: EndpointBinding,
    pub direct: Vec<SocketAddr>,
    pub relays: Vec<String>,
}

/// Why a text is not a ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TicketFault {
    NotATicket(&'static str),
    Binding(BindingFault),
    RelayUrl(String),
}

impl fmt::Display for TicketFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TicketFault::NotATicket(why) => write!(f, "not a peer ticket: {why}"),
            TicketFault::Binding(fault) => write!(f, "the ticket's binding is refused: {fault}"),
            TicketFault::RelayUrl(url) => {
                write!(f, "the ticket names a relay that is no URL: {url}")
            }
        }
    }
}

impl PeerTicket {
    pub fn machine(&self) -> MachineId {
        self.binding.machine
    }
    /// The ticket as one line: the prefix, then the ticket's bytes in lower-case base32.
    pub fn to_text(&self) -> String {
        let bytes = postcard::to_allocvec(self).expect("a ticket encodes");
        format!(
            "{TICKET_PREFIX}{}",
            data_encoding::BASE32_NOPAD
                .encode(&bytes)
                .to_ascii_lowercase()
        )
    }
    /// Reads a ticket's line and checks its binding's signature, bounds and relay URLs. Whether the machine stands in
    /// the vault is the roster's question.
    pub fn from_text(text: &str) -> Result<PeerTicket, TicketFault> {
        let text = text.trim();
        if text.len() > LONGEST_TICKET {
            return Err(TicketFault::NotATicket("longer than any ticket"));
        }
        let body = text
            .strip_prefix(TICKET_PREFIX)
            .ok_or(TicketFault::NotATicket(
                "it does not begin with oneiron-peer1:",
            ))?;
        let bytes = data_encoding::BASE32_NOPAD
            .decode(body.to_ascii_uppercase().as_bytes())
            .map_err(|_| TicketFault::NotATicket("its body is not base32"))?;
        let (ticket, rest) = postcard::take_from_bytes::<PeerTicket>(&bytes)
            .map_err(|_| TicketFault::NotATicket("its body does not decode"))?;
        if !rest.is_empty() {
            return Err(TicketFault::NotATicket("its body carries trailing bytes"));
        }
        ticket.binding.check().map_err(TicketFault::Binding)?;
        ticket.validate_addrs()?;
        Ok(ticket)
    }
    /// Checks the ticket's binding signature, address/relay bounds and relay URLs.
    pub fn check(&self) -> Result<(), TicketFault> {
        self.binding.check().map_err(TicketFault::Binding)?;
        self.validate_addrs().map(|_| ())
    }
    fn validate_addrs(&self) -> Result<Vec<RelayUrl>, TicketFault> {
        if self.direct.len() > MAX_DIRECT_ADDRS {
            return Err(TicketFault::NotATicket("too many direct addresses"));
        }
        if self.relays.len() > MAX_RELAYS {
            return Err(TicketFault::NotATicket("too many relays"));
        }
        for addr in &self.direct {
            if addr.ip().is_unspecified() || addr.port() == 0 {
                return Err(TicketFault::NotATicket(
                    "a direct address is unspecified or has port zero",
                ));
            }
        }
        let mut relays = Vec::with_capacity(self.relays.len());
        for relay in &self.relays {
            if relay.len() > MAX_RELAY_URL_LEN {
                return Err(TicketFault::NotATicket("a relay URL is too long"));
            }
            let url: RelayUrl = relay
                .parse()
                .map_err(|_| TicketFault::RelayUrl(relay.clone()))?;
            if !relays.contains(&url) {
                relays.push(url);
            }
        }
        Ok(relays)
    }
    /// The address iroh dials: the endpoint id, every unique direct address and every unique relay of the ticket.
    pub(crate) fn endpoint_addr(&self) -> Result<EndpointAddr, TicketFault> {
        let id = self.binding.check().map_err(TicketFault::Binding)?;
        let relays = self.validate_addrs()?;
        let mut seen_direct = BTreeSet::new();
        let mut addrs: Vec<TransportAddr> = Vec::with_capacity(self.direct.len() + relays.len());
        for &addr in &self.direct {
            if seen_direct.insert(addr) {
                addrs.push(TransportAddr::Ip(addr));
            }
        }
        for url in relays {
            addrs.push(TransportAddr::Relay(url));
        }
        Ok(EndpointAddr::from_parts(id, addrs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::TransportIdentity;
    use core_replica::path::PURPOSE_TRANSPORT_BINDING;
    use core_secret::Keystore;

    fn sample_ticket() -> PeerTicket {
        let mut ks = Keystore::in_memory();
        let handle = ks.generate();
        let signer = ks.signer_for(&handle, PURPOSE_TRANSPORT_BINDING).unwrap();
        let id = TransportIdentity::of_machine(&signer).unwrap();
        PeerTicket {
            binding: id.binding().clone(),
            direct: vec!["127.0.0.1:4242".parse().unwrap()],
            relays: vec!["https://relay.example.org".into()],
        }
    }

    #[test]
    fn ticket_rejects_trailing_bytes_excess_addrs_excess_relays_and_zero_ports() {
        let base = sample_ticket();
        assert_eq!(PeerTicket::from_text(&base.to_text()).unwrap(), base);

        let mut raw = postcard::to_allocvec(&base).unwrap();
        raw.push(0xAA);
        let trailing = format!(
            "{TICKET_PREFIX}{}",
            data_encoding::BASE32_NOPAD
                .encode(&raw)
                .to_ascii_lowercase()
        );
        assert!(
            PeerTicket::from_text(&trailing).is_err(),
            "trailing bytes after postcard payload must be refused"
        );

        let mut many_addrs = base.clone();
        many_addrs.direct = (1..=(MAX_DIRECT_ADDRS + 1) as u16)
            .map(|p| format!("127.0.0.1:{p}").parse().unwrap())
            .collect();
        assert!(
            PeerTicket::from_text(&many_addrs.to_text()).is_err(),
            "direct addr count over cap must be refused"
        );

        let mut many_relays = base.clone();
        many_relays.relays = (0..=MAX_RELAYS)
            .map(|i| format!("https://r{i}.example.org"))
            .collect();
        assert!(
            PeerTicket::from_text(&many_relays.to_text()).is_err(),
            "relay count over cap must be refused"
        );

        let mut zero_port = base.clone();
        zero_port.direct = vec!["127.0.0.1:0".parse().unwrap()];
        assert!(
            PeerTicket::from_text(&zero_port.to_text()).is_err(),
            "port 0 must be refused"
        );

        let mut unspec = base;
        unspec.direct = vec!["0.0.0.0:4242".parse().unwrap()];
        assert!(
            PeerTicket::from_text(&unspec.to_text()).is_err(),
            "unspecified IP must be refused"
        );
    }
}
