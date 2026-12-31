//! The path between a vault's machines over iroh (OF-535, cross-arch-0019 `#iroh`): QUIC between the machines
//! themselves, hole-punched where the networks allow it and carried by a private relay where they do not, so that a
//! user's machines reach each other with no open inbound port, no tailnet and no SSH.
//!
//! Four invariants stay the vault's own above iroh (cross-arch-0019:158, 442):
//! 1. **Discovery is the vault's machine roster alone.** The endpoint is built from `presets::Minimal` with one
//!    address lookup, a [`iroh::address_lookup::MemoryLookup`] filled from the peers' tickets ([`PeerTicket`]): no
//!    n0 DNS, no pkarr, no DHT, nothing published. A dial to an endpoint that no roster machine bound is refused
//!    before a packet leaves ([`Mesh`]'s connect hook).
//! 2. **Admission at the handshake.** A connection of the replica protocol is judged in `on_accepting`, before any
//!    stream is released: its authenticated endpoint id must be bound to a machine ([`EndpointBinding`], signed by
//!    the machine's own key), and the host's judge (the Gate's live roster) must stand that machine in with a grant
//!    of that protocol. Transport identity is not authority: the Gate still judges every unit that arrives.
//! 3. **The transport key is derived from the machine's own key**, domain-separated
//!    (`core_replica::path::PURPOSE_TRANSPORT_SECRET`), and bound to the machine by a signature under
//!    `core_replica::path::PURPOSE_TRANSPORT_BINDING` that peers check against the key in the `MACHINE` roster.
//! 4. **Path receipts.** Every connection says whether it runs direct (hole-punched) or relayed, every change of
//!    path, every refused attempt and every close is kept, newest first, for the owner ([`PathReceipt`]).
//!
//! One ALPN per protocol ([`alpn`]). On one replica connection, interactive sync (room, note and replica units) and
//! bulk bytes (artifact and media pieces) travel on separate QUIC streams ([`Lane`]): a large image never stands in
//! front of a note. The interactive stream is compressed with zstd (OF-604).
//!
//! The crate is synchronous at its face ([`Mesh::send`], [`Mesh::take`], [`Mesh::follow`]): it owns its own small
//! tokio runtime, so the host's loop and its `Port` never wait on the network.

mod config;
mod identity;
pub mod join;
mod mesh;
mod receipt;
mod roster;
mod ticket;
mod wire;

pub use config::{MeshConfig, PUBLIC_RELAYS_FOR_DEVELOPMENT_VAR, RelayChoice};
pub use identity::{BindingFault, EndpointBinding, TransportIdentity};
pub use mesh::{BulkOutboundRoom, BulkSendOutcome, Lane, Mesh, MeshCounts, MeshFault, RelayHealth};
pub use receipt::{Outcome, PathKind, PathReceipt, Side};
pub use roster::Judgement;
pub use ticket::{LONGEST_TICKET, MAX_DIRECT_ADDRS, MAX_RELAYS, PeerTicket, TicketFault};

/// The application protocols of the mesh, one ALPN each.
pub mod alpn {
    /// A single invite proof and redeem. Never a replica or a general-purpose RPC stream.
    pub const JOIN: &[u8] = b"oneiron/join/1";
    /// Replica's units between two machines of one vault, both lanes (interactive and bulk) on one connection.
    pub const REPLICA: &[u8] = b"oneiron/replica/1";
    /// A machine presents its [`crate::EndpointBinding`] to a peer before it dials the peer's other protocols: one
    /// stream of at most [`crate::mesh::LARGEST_BINDING`] bytes, judged by the peer's roster, then closed.
    pub const BIND: &[u8] = b"oneiron/bind/1";
}

/// The words a refusal or a close of the mesh ends in (in a [`PathReceipt`] and in the reason of a QUIC close).
pub mod words {
    /// The endpoint that connected is bound to no machine this machine knows.
    pub const ENDPOINT_UNKNOWN: &str = "path.endpoint_unknown";
    /// A presented binding does not check: not signed by the key its machine id is made from, or for another endpoint
    /// than the one that presented it.
    pub const BINDING_REFUSED: &str = "path.binding_refused";
    /// The machine is bound but the roster has not judged it yet (it was waited for, and the wait ran out).
    pub const AWAITING_JUDGEMENT: &str = "path.awaiting_judgement";
    /// The roster holds the machine, but its grants do not carry this protocol.
    pub const PROTOCOL_NOT_GRANTED: &str = "path.protocol_not_granted";
    /// The machine stood in the roster and no longer does: its connections are cut and it is not admitted again.
    pub const MACHINE_REVOKED: &str = "path.machine_revoked";
    /// No ticket of the machine is known: there is no address to dial it at.
    pub const NO_ROUTE: &str = "path.no_route";
    /// A dial did not reach the peer (no answer within the wait, or the network refused it).
    pub const DIAL_FAILED: &str = "path.dial_failed";
    /// A second connection between the same two machines: the one dialed by the machine with the lower id stays.
    pub const DUPLICATE_CONNECTION: &str = "path.duplicate_connection";
    /// The peer broke the mesh's framing (an unknown lane, a frame over the bound, bytes that do not decode).
    pub const FRAMING_BROKEN: &str = "path.framing_broken";
    /// The connection ended (the peer closed it, it idled out, or this machine stopped).
    pub const CONNECTION_ENDED: &str = "path.connection_ended";
    /// This machine's mesh stopped (the program stops, or the machine left the network).
    pub const MESH_STOPPED: &str = "path.mesh_stopped";
}
