//! A peer ticket: what a machine hands another so that the other can dial it, in one line of text (the join link,
//! a QR code, `--iroh-peer`). It names the machine by its signed [`EndpointBinding`] and gives the addresses the
//! machine is reached at: direct socket addresses and, for a machine behind NAT, the private relay it keeps a home at.

use crate::identity::{BindingFault, EndpointBinding};
use core_machine::MachineId;
use iroh::{EndpointAddr, RelayUrl, TransportAddr};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::SocketAddr;

/// The beginning of a ticket's text.
pub const TICKET_PREFIX: &str = "oneiron-peer1:";
/// The longest text read as a ticket.
const LONGEST_TICKET: usize = 4096;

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
    /// Reads a ticket's line and checks its binding's signature and its relay URLs. Whether the machine stands in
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
        let ticket: PeerTicket = postcard::from_bytes(&bytes)
            .map_err(|_| TicketFault::NotATicket("its body does not decode"))?;
        ticket.binding.check().map_err(TicketFault::Binding)?;
        for relay in &ticket.relays {
            relay
                .parse::<RelayUrl>()
                .map_err(|_| TicketFault::RelayUrl(relay.clone()))?;
        }
        Ok(ticket)
    }
    /// The address iroh dials: the endpoint id, every direct address and every relay of the ticket.
    pub(crate) fn endpoint_addr(&self) -> Result<EndpointAddr, TicketFault> {
        let id = self.binding.check().map_err(TicketFault::Binding)?;
        let mut addrs: Vec<TransportAddr> =
            self.direct.iter().copied().map(TransportAddr::Ip).collect();
        for relay in &self.relays {
            let url: RelayUrl = relay
                .parse()
                .map_err(|_| TicketFault::RelayUrl(relay.clone()))?;
            addrs.push(TransportAddr::Relay(url));
        }
        Ok(EndpointAddr::from_parts(id, addrs))
    }
}
