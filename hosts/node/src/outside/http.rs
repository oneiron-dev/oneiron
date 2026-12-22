//! The port through which a declared request leaves the vault's machines (the design, chapter 2, "Ports the core
//! declares and works without"): ONE HTTP/1.1 request over a socket of the standard library for each send, and one
//! for each look-up. No HTTP crate, no async runtime, no thread. Every read and write is bounded by the two values
//! of [`Network`] the opener hands in: a deadline for the whole request and a largest answer.
//!
//! How a request leaves is said by the destination's row of the opener's table. A row that says
//! [`Reached::over_tls`] (an `https` destination) leaves inside a TLS session and in no other way: the far side's
//! certificate is checked against the trusted roots and against the destination's name BEFORE a byte of the
//! request is written, a certificate that is refused fails the send with [`CERTIFICATE_REFUSED`], and nothing is
//! sent again in the clear. The trusted roots are the ones built into the host (the crate `webpki-roots`: two
//! hosts built from one commit trust the same roots) and [`Network::more_trusted_roots`]; nothing an opener hands
//! in takes the check away. Whether a certificate is in its time is read from this machine's clock. Every request
//! makes a session of its own (nothing of one session is kept for the next), with the one crypto provider `ring`.
//! A row that does not say so leaves in the clear, a placed login and the value an issuer is handed with it: for
//! this machine's loopback only, unless the row says [`Reached::leaves_in_the_clear_beyond_this_machine`].
//!
//! Where a request goes is said by the same row ([`Address`]): to one socket address the opener handed in, or
//! to an address the destination's name has when the request leaves. The host is where the network lives, so it
//! is the one place that asks a resolver ([`Resolver`]: this machine's, or the fixed addresses an opener hands
//! in, as every test does); a name that has no address fails the send with [`NAME_NOT_RESOLVED`]. The resolver
//! is asked last: a send that the row's own rule refuses, or whose side of a TLS session this host cannot make,
//! fails with that why, and nobody is asked for the name.
//!
//! What a send ends in: `Sent` with the far side's status and body when a whole answer came back, whatever its
//! status; `Failed` when no byte of the request left (no row for the name, a name that has no address, a
//! destination beyond this machine whose row neither says TLS nor lets a request leave in the clear, a request
//! whose own headers name one this host or the broker writes, a request that is not one request, a refused
//! connection, a certificate that is refused, a TLS session that was not made: [`NO_TLS_SESSION`], a deadline
//! that ran out before the first write of the request, in the clear or after the handshake); `Unknown` from the
//! first write of the request on, when no whole answer came back (a deadline that ran out after the dispatch is
//! unknown, never failed; so is an answer above the largest answer, one whose head names a length this host
//! cannot hold, one in a content coding or in a transfer coding other than "chunked", and a body cut short).
//!
//! Where an answer ends. One that names a length: there. One that names none: where the far side closes; over
//! TLS, where it closes its session, and a connection cut without that is a body cut short. One in the transfer
//! coding "chunked" is decoded: its chunks are joined to one body, its chunks' extensions and its trailers are
//! read and dropped, and every byte of it (size lines and trailers too) counts against the largest answer; a
//! chunk that is not as long as its size line says, a size that is no hex number, and an answer cut before its
//! last chunk and the end of its trailers, and one with a line after its last chunk that is no field, are
//! "unknown", and no part of a body is handed on. One that has no
//! body by HTTP's rules (to HEAD; 204; 304): at the end of its head. An interim answer (1xx) is passed over for
//! the answer after it.
//!
//! A named send (`OutsidePort::start_named`) is made of the same parts, to the endpoint it names and
//! to no row of the table, and its answer is handed back as it comes, by a job of its own: `named`.
//!
//! A plain read of any host (`OutsidePort::send_plain_read`) goes to the host its address names. One the table names
//! leaves as that row says. Any other is resolved when the read leaves, once, and is reached at its address's port:
//! over TLS, or in the clear when the address says `http` (such a read carries no login). Every address the read
//! would connect to is judged by the read's floor before the first connect ([`PlainRead::outside_the_floor`]), the
//! address of a row [`Address::Fixed`] too, and the read connects to those addresses and asks nobody again. One
//! that the floor holds refuses the read with the floor's word: nobody was connected to.

mod duplex;
mod named;

use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::effect::plain_read::PlainRead;
use core_gate::effect::duplex::DuplexConnection;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::named::Job;
use core_pack_api::FarAnswer;
use core_pack_api::outside::named::Endpoint;
use core_secret::broker::percent_encoded;
use rustls::client::Resumption;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{CertificateError, ClientConfig, ClientConnection, RootCertStore};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

/// The header every send carries the act's id in, so that the far side can tell a repeat from a new request.
pub const ACT_HEADER: &str = "Idempotency-Key";

/// The word the why of a failed send starts with when the far side's certificate was refused: an authority this
/// host does not trust, another name than the destination's, a certificate out of its time. No byte of the
/// request left.
pub const CERTIFICATE_REFUSED: &str = "outside.certificate_refused";

/// The word the why of a failed send starts with when no TLS session was made for another reason: the far side
/// closed or broke the handshake, the deadline ran out inside it, the destination's name is no name a
/// certificate can be checked against, a root handed in at open is no certificate. No byte of the request left.
pub const NO_TLS_SESSION: &str = "outside.no_tls_session";

/// The word the why of a failed send starts with when the destination's row says that its name is resolved when
/// a request leaves, and the name has no address. Nobody was connected to: no byte of the request left. A send
/// that fails before the resolver is asked (the row lets no request leave; this host's side of the TLS session
/// is not made: [`NO_TLS_SESSION`]) fails with that earlier why, whether the name has an address or not.
pub const NAME_NOT_RESOLVED: &str = "outside.name_not_resolved";

/// The socket address of a destination: the one the opener hands in, or the ones its name has when a request
/// leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Address {
    /// One socket address the opener hands in for the name. Nothing is resolved.
    Fixed(SocketAddr),
    /// The destination's name is resolved each time a request leaves, by [`Network::resolver`], and the request
    /// goes to this port of the first of the name's addresses that takes the connection. Nobody knows before
    /// then where the name leads, so such a row leaves over TLS, or in the clear under
    /// [`Reached::leaves_in_the_clear_beyond_this_machine`], and in no other way. The far side's certificate is
    /// checked against the NAME, as for a fixed address, never against an address the name resolved to.
    ResolvedAtPort(u16),
}

impl From<SocketAddr> for Address {
    fn from(address: SocketAddr) -> Address {
        Address::Fixed(address)
    }
}

/// Who is asked for the addresses of a name whose row says [`Address::ResolvedAtPort`].
#[derive(Clone, Debug)]
pub enum Resolver {
    /// This machine's resolver, through the standard library: the host is the one place of the workspace that
    /// asks it. The name is asked of it as every resolver is asked, outside any TLS session. Its wait is its
    /// own (the deadline of a request cannot be applied inside it); the time it took counts against the
    /// request's deadline, and a request whose deadline ran out by then fails before it connects.
    OfThisMachine,
    /// The addresses the opener hands in for names, and no other: a name that is not here does not resolve, and
    /// nobody outside the process is asked. What a test hands in, and what a network that reaches nothing has.
    Fixed(BTreeMap<String, Vec<IpAddr>>),
}

impl Resolver {
    /// The socket addresses of `name` at `port`, in the order they are tried; none when it does not resolve.
    fn addresses(&self, name: &str, port: u16) -> Vec<SocketAddr> {
        match self {
            Resolver::OfThisMachine => resolve(name, port),
            Resolver::Fixed(names) => names.get(name).into_iter().flatten().map(|address| SocketAddr::new(*address, port)).collect(),
        }
    }
}

// The system resolver has no timeout. During a program only the name lookup can
// outlive the wait: the worker has neither the request nor a socket to dispatch it on.
fn resolve(name: &str, port: u16) -> Vec<SocketAddr> {
    let lookup = move |name: &str| {
        (name, port).to_socket_addrs().map(Iterator::collect).unwrap_or_default()
    };
    let Some(until) = core_pack_api::runner::run_deadline() else {
        return lookup(name);
    };
    let name = name.to_owned();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(lookup(&name));
    });
    receive.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap_or_default()
}

/// Where one destination's name leads on the network.
#[derive(Clone, Debug)]
pub struct Reached {
    pub address: Address,
    /// The path under which the far side tells what became of a request, asked by the act's id: `GET <path><id>`
    /// answers 200 (it is there; the body is the body the request itself was answered with) or 404 (it is not).
    /// The look-up tells no status of the first answer: an answer found by a look-up is kept with the status 200.
    /// `None`: the service offers no look-up.
    pub look_up: Option<String>,
    /// True, the row of an `https` destination: a request for this destination leaves inside a TLS session and in
    /// no other way, after the far side's certificate was checked against the trusted roots and against the
    /// destination's name. The address may be anywhere. False: the request leaves in the clear.
    pub over_tls: bool,
    /// True: a request for this destination leaves in the clear for an address that is not this machine's
    /// loopback, or for wherever its name resolves, with the login placed in it. False, the default of every
    /// row: such a request does not leave.
    /// Not read for a row that says `over_tls`: that row never leaves in the clear.
    pub leaves_in_the_clear_beyond_this_machine: bool,
}

/// What a host is handed at open about the network: where each destination's name leads, and the two bounds of
/// every request. A name that is not in the table is not reached: its send fails before any byte leaves.
#[derive(Clone, Debug)]
pub struct Network {
    pub leads_to: BTreeMap<String, Reached>,
    /// The longest one request may take, from the connect to the last byte of the answer.
    pub deadline: Duration,
    /// The most bytes of one answer (head and body) that are read: no read asks for more than is still allowed.
    /// One byte beyond it is asked for, and kept nowhere, when an answer that names no length has filled it:
    /// only the far side's close there makes that answer whole. Inside a TLS session the reads are the
    /// session's: it may take up to one more record off the socket than is handed on, and frees it unread.
    pub largest_answer: usize,
    /// More authorities this host trusts for TLS beside the roots built into it, each ONE certificate in DER: a
    /// private authority, a test's own. It adds roots and cannot take the check away: a row that says `over_tls`
    /// is always checked against a root and against its name.
    pub more_trusted_roots: Vec<Vec<u8>>,
    /// Who is asked for the addresses of a name whose row says [`Address::ResolvedAtPort`]. A row with a fixed
    /// address asks nobody.
    pub resolver: Resolver,
}

impl Network {
    /// The network of a host that reaches no destination.
    pub fn reaching_nothing() -> Network {
        Network { leads_to: BTreeMap::new(), deadline: Duration::ZERO, largest_answer: 0, more_trusted_roots: Vec::new(), resolver: Resolver::Fixed(BTreeMap::new()) }
    }
}

/// The one value the base host hands the Gate for every port through which a request leaves. It keeps nothing
/// between a send and its look-up: a look-up is handed the look-up's own request when the pack that sent shaped
/// one (it is performed as one request, like a send, and its answer is read by that pack), else the send's request
/// again (this port then asks `GET <the table's look-up path><the act's id>` and reads the status).
pub struct HttpPort {
    network: Network,
    /// What every TLS session of this port is made with, read once at open. `Err`: a root handed in is no
    /// certificate, and every send over TLS fails with this why.
    tls: Result<Arc<ClientConfig>, String>,
    /// Host-owned pool of active and warm idle duplex connections keyed by `SessionBook`
    /// generation.
    duplex: Arc<duplex::Pool>,
}

/// What every TLS session is made with: the roots built in and the roots handed in, the one crypto provider, the
/// far side's certificate always checked, and nothing of a session kept for the next one.
fn tls_settings(more_trusted_roots: &[Vec<u8>]) -> Result<Arc<ClientConfig>, String> {
    let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    for (n, root) in more_trusted_roots.iter().enumerate() {
        roots.add(CertificateDer::from(root.as_slice())).map_err(|e| format!("{NO_TLS_SESSION}: the trusted root number {n} handed to this host at open is no certificate ({e})"))?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(|e| format!("{NO_TLS_SESSION}: {e}"))?;
    let mut settings = builder.with_root_certificates(roots).with_no_client_auth();
    settings.resumption = Resumption::disabled();
    Ok(Arc::new(settings))
}

/// A socket whose every read and write ends by `until`: the one place the deadline of a request is applied, for
/// a request in the clear and for the handshake and the records of a TLS session alike.
struct Bounded {
    socket: TcpStream,
    until: Instant,
    /// True from the first write this socket was handed since [`HttpPort::dispatch`] began: from then on nobody
    /// can tell how much the far side took. A write the deadline ended before it began hands the socket nothing.
    wrote: bool,
}

/// The time left until `until`, when any is.
fn left(until: Instant) -> Option<Duration> {
    until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero())
}

impl Bounded {
    fn left(&self) -> std::io::Result<Duration> {
        left(self.until).ok_or_else(|| std::io::ErrorKind::TimedOut.into())
    }
}

impl Read for Bounded {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.socket.set_read_timeout(Some(self.left()?))?;
        self.socket.read(buffer)
    }
}

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.socket.set_write_timeout(Some(self.left()?))?;
        self.wrote = true;
        self.socket.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.socket.flush()
    }
}

/// A connection to the first of `addresses` that takes one before `until`. `Err`: the why of the last one that
/// took none, or that the name of `destination` has no address. A connection that is not made has taken no byte
/// of a request, so the next address is tried; each is given an even share of the time that is left, so that an
/// address that never answers leaves time for the ones after it.
fn connected(destination: &str, addresses: &[SocketAddr], until: Instant) -> Result<TcpStream, String> {
    let mut why = format!("{NAME_NOT_RESOLVED}: the name of the destination {destination:?} has no address when the request leaves");
    for (tried, address) in addresses.iter().enumerate() {
        let left = left(until).ok_or("the deadline handed to this host leaves no time to connect")?;
        let still_to_try = u32::try_from(addresses.len() - tried).unwrap_or(u32::MAX);
        match TcpStream::connect_timeout(address, left / still_to_try) {
            Ok(socket) => return Ok(socket),
            Err(e) => why = format!("no connection: {}", e.kind()),
        }
    }
    Err(why)
}

/// What is wrong with a certificate, in this host's own words: the why of a failed send is kept in the vault, and
/// nothing the far side wrote into its certificate enters it.
fn refused_because(reason: &CertificateError) -> &'static str {
    match reason {
        // An authority that only bears a trusted authority's name is told by its signature.
        CertificateError::UnknownIssuer | CertificateError::BadSignature => "no authority this host trusts signed it",
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => "it is not for the destination's name",
        CertificateError::Expired | CertificateError::ExpiredContext { .. } | CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => "it is out of its time by this machine's clock",
        _ => "it is no certificate this host accepts",
    }
}

/// Why the handshake of a TLS session with `destination` ended: the certificate's own word when the far side's
/// certificate was refused, the other word for every other end (named by its kind alone).
fn no_session(destination: &str, error: &std::io::Error) -> String {
    match error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) {
        Some(rustls::Error::InvalidCertificate(reason)) => format!("{CERTIFICATE_REFUSED}: the certificate the destination {destination:?} showed is refused: {}; no byte of the request left, and a destination whose row says `over_tls` is never sent to in the clear", refused_because(reason)),
        Some(rustls::Error::AlertReceived(alert)) => format!("{NO_TLS_SESSION}: the destination {destination:?} ended the handshake with the alert {alert:?}; no byte of the request left"),
        Some(_) => format!("{NO_TLS_SESSION}: the handshake with the destination {destination:?} broke the rules of TLS; no byte of the request left"),
        None => format!("{NO_TLS_SESSION}: no TLS session with the destination {destination:?} ({}); no byte of the request left", error.kind()),
    }
}

/// How a request was lost.
enum Lost {
    BeforeAnyByte(String),
    AfterBytesLeft,
    /// The floor of a plain read holds an address the read would connect to: nobody was connected to.
    InTheFloor(Refusal),
}

/// Where one request goes: the name its far side is known by, the row that says how it leaves, and, of a plain read
/// of any host, the read whose floor judges the addresses.
struct Way<'a> {
    name: &'a str,
    reached: &'a Reached,
    read: Option<&'a PlainRead>,
}

/// The row of a host the opener's table does not name, for a plain read of it: the host's address, or the ones its
/// name has when the read leaves.
fn row_of(read: &PlainRead) -> Reached {
    let address = match read.host().parse() {
        Ok(address) => Address::Fixed(SocketAddr::new(address, read.port())),
        Err(_) => Address::ResolvedAtPort(read.port()),
    };
    Reached {
        address,
        look_up: None,
        over_tls: !read.in_the_clear(),
        leaves_in_the_clear_beyond_this_machine: read.in_the_clear(),
    }
}

/// The headers this port writes itself. A request's own headers name none of them, in any letter case, nor the
/// header its login is placed in: two values under one name would leave the far side to choose which one holds.
const WRITTEN_BY_THE_HOST: [&str; 5] = ["host", "content-length", "connection", "transfer-encoding", ACT_HEADER];

/// The first of the request's own headers that names a header this host or the broker writes.
fn a_header_written_for_it(wire: &WireRequest) -> Option<&str> {
    let placed = wire.header.as_ref().map(|(name, _)| name.as_str());
    let own = wire.headers.iter().map(|(name, _)| name.as_str());
    own.into_iter().find(|name| WRITTEN_BY_THE_HOST.into_iter().chain(placed).any(|written| written.eq_ignore_ascii_case(name)))
}

impl HttpPort {
    pub fn new(network: Network) -> HttpPort {
        HttpPort {
            tls: tls_settings(&network.more_trusted_roots),
            network,
            duplex: duplex::Pool::new(),
        }
    }

    /// Where `destination` leads, when a request may leave for it: a row that says `over_tls`, a fixed address
    /// on this machine's loopback, or a row that says that a request leaves in the clear (for a fixed address
    /// beyond this machine, or for a name that is resolved when the request leaves: the verdict falls before
    /// anybody is asked for the name). The refusal names the two fields.
    fn reached(&self, destination: &str) -> Result<&Reached, String> {
        let reached = self.network.leads_to.get(destination).ok_or_else(|| format!("this host is handed no address for the destination {destination:?}"))?;
        let on_this_machine = match reached.address {
            Address::Fixed(address) => address.ip().is_loopback(),
            Address::ResolvedAtPort(_) => false,
        };
        if reached.over_tls || on_this_machine || reached.leaves_in_the_clear_beyond_this_machine {
            return Ok(reached);
        }
        Err(format!("the destination {destination:?} leads beyond this machine, or wherever its name resolves, and its row of the network table does not say `over_tls`: a request, and a login placed in it, leaves in the clear only when the row says `leaves_in_the_clear_beyond_this_machine`"))
    }

    /// One request and what became of it. `read`: it is a plain read of any host. `Err`: that read's floor refused it.
    fn sent(&self, act: Id, request: &[u8], read: Option<&PlainRead>) -> Result<SendOutcome, Refusal> {
        let Some(mut wire) = WireRequest::read(request) else {
            let why = "the port was handed no wire request".to_string();
            return Ok(SendOutcome::Failed { why });
        };
        let outcome = self.send_wire(act, &wire, read);
        wipe(&mut wire);
        match outcome {
            Ok(answer) => Ok(SendOutcome::Sent { answer: answer.encode() }),
            Err(Lost::BeforeAnyByte(why)) => Ok(SendOutcome::Failed { why }),
            Err(Lost::AfterBytesLeft) => Ok(SendOutcome::Unknown),
            Err(Lost::InTheFloor(refusal)) => Err(refusal),
        }
    }

    /// The send of `wire`: its own headers after the act's id, the header the login was placed in last. `read`: a
    /// plain read of any host, which leaves for a host the table does not name too.
    fn send_wire(&self, act: Id, wire: &WireRequest, read: Option<&PlainRead>) -> Result<FarAnswer, Lost> {
        let named = self.network.leads_to.contains_key(&wire.destination);
        let unnamed = read.filter(|_| !named).map(|read| (read.host(), row_of(read)));
        let way = match &unnamed {
            Some((name, reached)) => Way { name, reached, read },
            None => {
                let reached = self.reached(&wire.destination).map_err(Lost::BeforeAnyByte)?;
                Way { name: &wire.destination, reached, read }
            }
        };
        if let Some(name) = a_header_written_for_it(wire) {
            return Err(Lost::BeforeAnyByte(format!("the request's own headers name {name:?}, a header this host or the broker writes")));
        }
        let act_id = act.to_hex();
        let own = wire.headers.iter().map(|(name, value)| (name.as_str(), value.as_bytes()));
        let headers: Vec<(&str, &[u8])> = [(ACT_HEADER, act_id.as_bytes())].into_iter().chain(own).chain(placed(wire)).collect();
        let head = head_of(&wire.method, &wire.destination, &wire.path, &wire.query, &headers, wire.payload.len())
            .ok_or_else(|| Lost::BeforeAnyByte("the request's method, path, destination or a header is not one line of HTTP".to_string()))?;
        self.perform(way, &wire.method, &head, &wire.payload, wire.within_ms)
    }

    /// The look-up of `wire`: `GET <look-up path><act's id>` at the request's own destination, with the login
    /// placed as for the send, so that the far side knows who asks.
    fn look_up_wire(&self, act: Id, wire: &WireRequest) -> LookUp {
        let asked = self.reached(&wire.destination).ok().and_then(|reached| Some((reached, reached.look_up.as_ref()?)));
        let Some((reached, path)) = asked else { return LookUp::CannotTell };
        let Some(head) = head_of("GET", &wire.destination, &format!("{path}{}", act.to_hex()), &[], &placed(wire).collect::<Vec<_>>(), 0) else { return LookUp::CannotTell };
        let way = Way { name: &wire.destination, reached, read: None };
        match self.perform(way, "GET", &head, &[], wire.within_ms) {
            Ok(answer) if answer.status == 200 => LookUp::Sent { answer: answer.encode() },
            Ok(answer) if answer.status == 404 => LookUp::NotThere,
            _ => LookUp::CannotTell,
        }
    }

    /// One request and its whole answer, inside the deadline: in the clear, or inside a TLS session of its own
    /// when the destination's row says so. `within_ms`, the time the Gate says an awaited send has left (MW-1),
    /// stands in place of the network's one deadline.
    fn perform(&self, way: Way, method: &str, head: &[u8], payload: &[u8], within_ms: Option<u64>) -> Result<FarAnswer, Lost> {
        let Way { name: destination, reached, read } = way;
        let timeout = within_ms.map_or(self.network.deadline, Duration::from_millis);
        let until = Instant::now() + core_pack_api::runner::limit_wait(timeout);
        let before = |why: String| Lost::BeforeAnyByte(why);
        // A session that cannot be made connects nowhere.
        let session = if reached.over_tls { Some(self.session(destination).map_err(before)?) } else { None };
        let addresses = match reached.address {
            Address::Fixed(address) => vec![address],
            Address::ResolvedAtPort(port) => self.network.resolver.addresses(destination, port),
        };
        // The one place that knows where a plain read would connect to, before it connects.
        let addresses = match read {
            Some(read) => read.outside_the_floor(addresses).map_err(Lost::InTheFloor)?,
            None => addresses,
        };
        let mut socket = Bounded { socket: connected(destination, &addresses, until).map_err(before)?, until, wrote: false };
        let Some(mut session) = session else { return self.dispatch(&mut socket, None, method, head, payload) };
        // The far side's certificate is checked inside the handshake. The request is handed to the session only
        // after the handshake ended well: a refused certificate has seen no byte of it.
        while session.is_handshaking() {
            session.complete_io(&mut socket).map_err(|e| before(no_session(destination, &e)))?;
        }
        self.dispatch(&mut socket, Some(&mut session), method, head, payload)
    }

    /// The request written to `socket` and its whole answer read: inside `session`, whose handshake has ended,
    /// when the destination's row says TLS. "Unknown" starts at the first write of the request: a request lost
    /// before the socket was handed a byte of it (the deadline ran out after the connect, or after the
    /// handshake) is a failed send.
    fn dispatch(&self, socket: &mut Bounded, session: Option<&mut ClientConnection>, method: &str, head: &[u8], payload: &[u8]) -> Result<FarAnswer, Lost> {
        socket.wrote = false;
        let answer = match session {
            Some(session) => self.exchange(&mut rustls::Stream::new(session, socket), method, head, payload),
            None => self.exchange(socket, method, head, payload),
        };
        answer.map_err(|lost| match lost {
            Lost::AfterBytesLeft if !socket.wrote => Lost::BeforeAnyByte("the deadline handed to this host ran out before the first byte of the request was written".to_string()),
            lost => lost,
        })
    }

    /// This host's side of a new TLS session with `destination`, whose certificate will be checked against that
    /// name. Nothing is sent yet.
    fn session(&self, destination: &str) -> Result<ClientConnection, String> {
        let name = ServerName::try_from(destination.to_string()).map_err(|_| format!("{NO_TLS_SESSION}: the destination {destination:?} is no name a certificate can be checked against"))?;
        ClientConnection::new(self.tls.clone()?, name).map_err(|e| format!("{NO_TLS_SESSION}: {e}"))
    }

    /// The request written to `stream` and its whole answer read from it. `method` is the request's: it says
    /// with the answer's status whether the answer has a body.
    fn exchange(&self, stream: &mut (impl Read + Write), method: &str, head: &[u8], payload: &[u8]) -> Result<FarAnswer, Lost> {
        // From the first write on nobody can tell how much the far side took.
        for mut rest in [head, payload] {
            while !rest.is_empty() {
                let written = stream.write(rest).ok().filter(|n| *n > 0).ok_or(Lost::AfterBytesLeft)?;
                rest = &rest[written..];
            }
        }
        // What is read of the answer is wiped when this returns: the far side may send a login back.
        let mut bytes = Zeroizing::new(Vec::new());
        let mut chunk = Zeroizing::new([0u8; 8192]);
        let mut head: Option<AnswerHead> = None;
        // Where the answer's head starts: after every interim answer the far side wrote before it.
        let mut starts_at = 0;
        loop {
            if head.is_none() {
                if let Some(end) = bytes[starts_at..].windows(4).position(|w| w == b"\r\n\r\n").map(|end| starts_at + end) {
                    // An answer that says it ends beyond the largest answer is never read to its end.
                    let within = |head: &AnswerHead| !matches!(head.ends, Ends::At(ends_at) if ends_at > self.network.largest_answer);
                    let read = AnswerHead::read(method, &bytes[starts_at..end], end + 4).filter(within).ok_or(Lost::AfterBytesLeft)?;
                    // An interim answer (1xx) is no answer of the request: the next head is read. Its bytes
                    // stay counted against the largest answer.
                    if (100..200).contains(&read.status) {
                        starts_at = read.body_at;
                        continue;
                    }
                    head = Some(read);
                }
            }
            match head {
                Some(AnswerHead { status, body_at, ends: Ends::At(ends_at) }) if bytes.len() >= ends_at => {
                    return Ok(FarAnswer { status, body: bytes[body_at..ends_at].to_vec(), headers: handed_headers(&bytes[starts_at..body_at - 4]) });
                }
                // A chunked answer is whole with its last chunk and trailers, and is handed on whole or not at
                // all. Its size lines and trailers count against the largest answer like every byte read.
                Some(AnswerHead { status, body_at, ends: Ends::AfterTheLastChunk }) => {
                    let whole = unchunked(&bytes[body_at..], self.network.largest_answer - body_at).map_err(|_| Lost::AfterBytesLeft)?;
                    if let Some(body) = whole {
                        return Ok(FarAnswer { status, body, headers: handed_headers(&bytes[starts_at..body_at - 4]) });
                    }
                }
                _ => {}
            }
            // No read asks for more than is still allowed. With nothing allowed, an answer that named no length
            // is asked for one byte, kept nowhere: it is whole only when the far side has closed there. Every
            // other answer is not whole inside the bound, and nothing more is asked of the far side.
            let allowed = self.network.largest_answer - bytes.len();
            if allowed == 0 && !matches!(head, Some(AnswerHead { ends: Ends::WhereTheFarSideCloses, .. })) {
                return Err(Lost::AfterBytesLeft);
            }
            let asked = allowed.clamp(1, chunk.len());
            match stream.read(&mut chunk[..asked]) {
                // The far side closed (over TLS: closed its session): an answer that named no length ends here,
                // any other is cut short.
                Ok(0) => {
                    return match head {
                        Some(AnswerHead { status, body_at, ends: Ends::WhereTheFarSideCloses }) => {
                            let headers = handed_headers(&bytes[starts_at..body_at - 4]);
                            Ok(FarAnswer { status, body: bytes.split_off(body_at), headers })
                        }
                        _ => Err(Lost::AfterBytesLeft),
                    };
                }
                Ok(n) if n <= allowed => bytes.extend_from_slice(&chunk[..n]),
                _ => return Err(Lost::AfterBytesLeft),
            }
        }
    }
}

impl OutsidePort for HttpPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let sent = self.sent(act, request, None);
        sent.unwrap_or_else(|refusal| SendOutcome::Failed { why: refusal.to_string() })
    }

    fn send_plain_read(&self, act: Id, request: &[u8], read: &PlainRead) -> Result<SendOutcome, Refusal> {
        self.sent(act, request, Some(read))
    }

    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        let Some(mut wire) = WireRequest::read(request) else { return LookUp::CannotTell };
        // The look-up's own request (the pack shaped it) is one request like a send, and its answer goes back
        // unread; for a send's request this port asks its own question by the act's id.
        let told = match wire.is_look_up {
            true => self.send_wire(act, &wire, None).map_or(LookUp::CannotTell, |answer| LookUp::Answered { answer: answer.encode() }),
            false => self.look_up_wire(act, &wire),
        };
        wipe(&mut wire);
        told
    }

    /// A named send, to the endpoint it names and to no row of the network table: its job reads
    /// the answer beside the caller's loop and hands it on as it comes (`named`). Every way it
    /// ends is told by the job's end, so the port starts every named send it is asked for.
    fn start_named(
        &self,
        endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        Ok(named::start(self, endpoint, sent_under, wire_bytes))
    }

    fn connect(
        &self,
        endpoint: &Endpoint,
        generation: u64,
        sent_under: Id,
        max_message_bytes: usize,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn DuplexConnection>, Refusal> {
        Ok(duplex::connect(
            self,
            &self.duplex,
            endpoint,
            generation,
            sent_under,
            max_message_bytes,
            wire_bytes,
        ))
    }

    fn close_duplex(&self, generation: u64) {
        self.duplex.close(generation);
    }

    fn has_live_work(&self) -> bool {
        self.duplex.has_live_work()
    }
}

/// The header the broker placed the login in, when the request names one.
fn placed(wire: &WireRequest) -> impl Iterator<Item = (&str, &[u8])> {
    wire.header.iter().map(|(name, value)| (name.as_str(), value.as_slice()))
}

/// Wipes what a wire request holds of a login and of what was sent.
fn wipe(wire: &mut WireRequest) {
    if let Some((_, value)) = wire.header.as_mut() {
        value.zeroize();
    }
    wire.payload.zeroize();
}

/// The head of one request: the one place a request is written. `headers` holds, in order, every header beside the
/// three this port writes itself; one of them may carry a secret's bytes, so the head is wiped when it is dropped.
/// A query's keys and values are percent-encoded by Secret's one encoder. `None`: a part of the request would break the line it is written
/// on.
fn head_of(method: &str, destination: &str, path: &str, query: &[(String, String)], headers: &[(&str, &[u8])], length: usize) -> Option<Zeroizing<Vec<u8>>> {
    let word = |text: &str| !text.is_empty() && !text.bytes().any(|b| b.is_ascii_control() || b == b' ');
    let names = headers.iter().map(|(name, _)| *name);
    if !path.starts_with('/') || ![method, destination, path].into_iter().chain(names).all(word) || headers.iter().any(|(name, value)| name.contains(':') || value.iter().any(u8::is_ascii_control)) {
        return None;
    }
    let room = headers.iter().map(|(name, value)| name.len() + value.len() + 4).sum::<usize>() + query.iter().map(|(key, value)| 3 * (key.len() + value.len()) + 2).sum::<usize>();
    let mut head = Zeroizing::new(Vec::with_capacity(128 + method.len() + destination.len() + path.len() + room));
    write!(head, "{method} {path}").ok()?;
    let percent = |text: &str| percent_encoded(text.as_bytes(), b"0123456789ABCDEF");
    for (n, (key, value)) in query.iter().enumerate() {
        head.push(if n == 0 && !path.contains('?') { b'?' } else { b'&' });
        head.extend_from_slice(&[percent(key), b"=".to_vec(), percent(value)].concat());
    }
    write!(head, " HTTP/1.1\r\nHost: {destination}\r\nContent-Length: {length}\r\nConnection: close\r\n").ok()?;
    for (name, value) in headers {
        head.extend_from_slice(name.as_bytes());
        head.extend_from_slice(b": ");
        head.extend_from_slice(value);
        head.extend_from_slice(b"\r\n");
    }
    head.extend_from_slice(b"\r\n");
    Some(head)
}

/// Where the body of an answer ends.
#[derive(Clone, Copy)]
enum Ends {
    /// At this byte of the answer: its head names a length, or it has no body.
    At(usize),
    /// Its head names no length.
    WhereTheFarSideCloses,
    /// Its head names the transfer coding "chunked".
    AfterTheLastChunk,
}

/// The headers of an answer's head that are handed on with it: the ones the contract names
/// (`FarAnswer::names_a_handed_header`), inside its two bounds, each name and value AS THE FAR SIDE WROTE IT, so
/// that the broker strips a secret value from them in the bytes it came in; the broker writes the names in lower
/// case after its strip (`FarAnswer::handed`). `head` is the head [`AnswerHead::read`] took, its first line
/// included. A field whose name or value is no text is not handed; nothing else of the head leaves this port: no
/// `set-cookie`, no challenge, nothing a far side sends to carry a login.
fn handed_headers(head: &[u8]) -> Vec<(String, String)> {
    let text = |bytes| std::str::from_utf8(bytes).ok();
    let named = lines(head).skip(1).filter_map(field).filter_map(|(name, value)| Some((text(name)?, text(value)?)));
    let named = named.filter(|(name, value)| FarAnswer::names_a_handed_header(name) && value.len() <= FarAnswer::HEADER_VALUE_AT_MOST);
    named.take(FarAnswer::HEADERS_AT_MOST).map(|(name, value)| (name.to_string(), value.to_string())).collect()
}

/// What the head of an answer says: the status, where the body starts, and where it ends.
#[derive(Clone, Copy)]
struct AnswerHead {
    status: u16,
    body_at: usize,
    ends: Ends,
}

/// The body of a chunked answer (RFC 9112, 7.1), from the bytes after the answer's head. `Ok(None)`: the last
/// chunk or the end of the trailers has not come yet. `Err`: the bytes are no chunked body, with the reason. A
/// chunk's extension and every trailer are read and dropped; a size line that holds anything but a size and
/// extensions as the grammar writes them, and a line after the last chunk that is no field, make the bytes no
/// chunked body. One thing is read that the grammar does not write: blanks and tabs that end a size line, behind
/// the size or behind its last extension, as far sides pad a size with them. `room` is what the largest answer leaves for the
/// coded body: a chunk whose size line says that it ends beyond it is refused at its size line, and the port
/// asks the far side for nothing more (what the read that brought the size line took behind it is dropped).
/// Nothing is copied before the body is whole.
fn unchunked(coded: &[u8], room: usize) -> Result<Option<Vec<u8>>, &'static str> {
    let line = |from: usize| line_of(&coded[from..]).map(|(line, after)| (line, coded.len() - after.len()));
    let (mut chunks, mut at) = (Vec::new(), 0);
    loop {
        let Some((size_line, data_at)) = line(at) else { return Ok(None) };
        let size = chunk_size(size_line)?;
        if size == 0 {
            // After the last chunk: the trailers, one line each, up to an empty line.
            let mut at = data_at;
            loop {
                match line(at) {
                    None => return Ok(None),
                    Some((trailer, _)) if trailer.is_empty() => return Ok(Some(chunks.concat())),
                    Some((trailer, next)) if field(trailer).is_some() => at = next,
                    Some(_) => return Err(TRAILER_IS_NO_FIELD),
                }
            }
        }
        let ends_at = data_at.checked_add(size).filter(|ends_at| room.checked_sub(2).is_some_and(|room| *ends_at <= room)).ok_or(CHUNK_BEYOND_THE_BOUND)?;
        match coded.get(ends_at..ends_at + 2) {
            None => return Ok(None),
            Some(b"\r\n") => chunks.push(&coded[data_at..ends_at]),
            Some(_) => return Err(CHUNK_LIES),
        }
        at = ends_at + 2;
    }
}

/// The size a chunk's size line says (RFC 9112, 7.1): the hex digits the line starts with, nothing
/// standing before them, and behind them only what the grammar of a chunk's extension allows. The
/// one reading of a size line, for a body read whole ([`unchunked`]) and one read as it comes.
fn chunk_size(size_line: &[u8]) -> Result<usize, &'static str> {
    let digits_end = size_line.iter().position(|b| !b.is_ascii_hexdigit());
    let (digits, behind) = size_line.split_at(digits_end.unwrap_or(size_line.len()));
    let hex = std::str::from_utf8(digits).ok().filter(|digits| !digits.is_empty());
    let size = hex.and_then(|digits| usize::from_str_radix(digits, 16).ok()).ok_or(NO_HEX_SIZE)?;
    is_chunk_extensions(behind).then_some(size).ok_or(NO_CHUNK_EXTENSION)
}

const NO_HEX_SIZE: &str = "a chunk's size is no hex number this machine counts to";
const CHUNK_BEYOND_THE_BOUND: &str = "a chunk's size line says that it ends beyond the largest answer";
const CHUNK_LIES: &str = "a chunk is not as long as its size line says";
const NO_CHUNK_EXTENSION: &str = "what stands behind a chunk's size is no chunk extension";
const TRAILER_IS_NO_FIELD: &str = "a line after the last chunk is no field";

/// The name and the value of `line` when it is one field of HTTP (RFC 9110, 5.1 and 5.5): a name that is a token,
/// a colon, and a value that holds no control byte but a tab. The blanks and tabs around the value are no part
/// of it; nothing stands around the name.
fn field(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = line.iter().position(|b| *b == b':')?;
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    let is_a_field = after_token(name).is_some_and(<[u8]>::is_empty) && value.iter().all(|b| *b == b'\t' || !b.is_ascii_control());
    is_a_field.then(|| (name, unpadded(value)))
}

/// True when `behind_the_size`, what a chunk's size line holds behind its size, is what the grammar allows there
/// (RFC 9112, 7.1.1) and nothing else: extensions, each a ";", a name that is a token and, behind a "=", a value
/// that is a token or a quoted string, with blanks and tabs around the ";" and the "=". Blanks and tabs may end
/// the line, as far sides pad a size with them.
fn is_chunk_extensions(behind_the_size: &[u8]) -> bool {
    let mut rest = unpadded(behind_the_size);
    while let [b';', name @ ..] = rest {
        let Some(after_name) = after_token(unpadded(name)) else { return false };
        rest = unpadded(after_name);
        if let [b'=', value @ ..] = rest {
            let value = unpadded(value);
            let Some(after_value) = after_token(value).or_else(|| after_quoted(value)) else { return false };
            rest = unpadded(after_value);
        }
    }
    rest.is_empty()
}

/// What stands in `bytes` behind the quoted string of HTTP they start with (RFC 9110, 5.6.4): between two double
/// quotes, bytes that are no control byte but a tab, where a backslash takes the byte behind it with it. `None`:
/// they start with no quoted string, or it does not end.
fn after_quoted(bytes: &[u8]) -> Option<&[u8]> {
    let mut rest = bytes.strip_prefix(b"\"")?;
    loop {
        rest = match rest {
            [b'"', after @ ..] => return Some(after),
            [b'\\', b'\t' | b' '..=b'~' | 0x80.., after @ ..] => after,
            [b'\\', ..] => return None,
            [b'\t' | b' '..=b'~' | 0x80.., after @ ..] => after,
            _ => return None,
        };
    }
}

/// What stands in `bytes` behind the token of HTTP they start with (RFC 9110, 5.6.2). `None`: they start with
/// no token.
fn after_token(bytes: &[u8]) -> Option<&[u8]> {
    let end = bytes.iter().position(|b| !(b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b))).unwrap_or(bytes.len());
    (end > 0).then(|| &bytes[end..])
}

impl AnswerHead {
    /// `None`: not the head of an HTTP answer (its first line is read by [`status_of`] before any rule of the
    /// answer's end is applied), a line behind the first that is no field ([`field`]: a length or a coding
    /// written as this port does not read it is never passed over; a folded line is such a line and is not
    /// unfolded, as this port sends to services and not through proxies), a body in a transfer coding other than
    /// "chunked" alone or in a content coding (this port decodes neither, and the broker strips a login from the
    /// bytes as they are), a length that is no number this machine counts to, or two lengths that differ. The
    /// length is the far side's number: no sum is made of it unchecked. "chunked" wins over a length named beside
    /// it (RFC 9112, 6.3): what that length says counts for nothing then, and refuses nothing.
    ///
    /// The head is read as bytes, in one pass and with no list kept. The status is three decimal digits from 100
    /// to 599 and a length is decimal digits and nothing else; the names and the values that say where the answer
    /// ends are compared as ASCII; no other field is decoded as text, so a value that is no text refuses no answer.
    ///
    /// `method` is the request's. HTTP's answers with no body end with their head, whatever length or coding
    /// their headers name: every answer to HEAD, and every answer 1xx, 204 or 304 (RFC 9112, 6.3).
    fn read(method: &str, head: &[u8], body_at: usize) -> Option<AnswerHead> {
        let mut lines = lines(head);
        let status = status_of(lines.next()?)?;
        let no_body = method == "HEAD" || matches!(status, 100..=199 | 204 | 304);
        // What the lengths named so far say: `None`, no length is named; `Some(None)`, they name no one end (a
        // length that is no number this machine counts to, or two that differ: neither is taken).
        let (mut length, mut chunked) = (None, false);
        for line in lines {
            // Every line behind the first is a field, in an answer with no body too, where it ends nothing.
            let (name, value) = field(line)?;
            if no_body {
                continue;
            }
            let coded = name.eq_ignore_ascii_case(b"content-encoding") && !value.eq_ignore_ascii_case(b"identity");
            // One line that says "chunked" and nothing else is the one transfer coding read.
            let other_coding = name.eq_ignore_ascii_case(b"transfer-encoding") && (chunked || !value.eq_ignore_ascii_case(b"chunked"));
            if coded || other_coding {
                return None;
            }
            chunked |= name.eq_ignore_ascii_case(b"transfer-encoding");
            if name.eq_ignore_ascii_case(b"content-length") {
                let ends_at = number(value).and_then(|length| body_at.checked_add(length));
                length = Some(ends_at.filter(|ends_at| length.is_none_or(|first| first == Some(*ends_at))));
            }
        }
        // The transfer coding is decided before a length counts: beside "chunked" a length ends nothing and
        // refuses nothing, whatever it says.
        let ends = match (no_body, chunked, length) {
            (true, ..) => Ends::At(body_at),
            (false, true, _) => Ends::AfterTheLastChunk,
            (false, false, None) => Ends::WhereTheFarSideCloses,
            (false, false, Some(ends_at)) => Ends::At(ends_at?),
        };
        Some(AnswerHead { status, body_at, ends })
    }
}

/// The status the first line of an answer names (RFC 9112, 4): the version, `HTTP/1.0` or `HTTP/1.1` and no other
/// (this port writes HTTP/1.1; an answer that names another version on its wire is no answer to it), then a blank
/// and three decimal digits that write a number from 100 to 599 (RFC 9110, 15), which end the line or stand
/// before a blank. The reason behind that blank is dropped unread, and holds only tabs, blanks, visible
/// characters and bytes above ASCII: a carriage return alone, or any other control byte, in it makes the line no
/// answer's. `None`: the line starts no HTTP answer, and nothing else of its head is read.
fn status_of(first_line: &[u8]) -> Option<u16> {
    let [b'1', b'.', b'0' | b'1', b' ', behind_the_version @ ..] = first_line.strip_prefix(b"HTTP/")? else { return None };
    let (digits, reason) = behind_the_version.split_at_checked(3)?;
    let reason_as_written = matches!(reason, [] | [b' ', ..]) && reason.iter().all(|b| matches!(b, b'\t' | b' '..=b'~' | 0x80..));
    let status = number(digits).filter(|status| reason_as_written && (100..=599).contains(status))?;
    u16::try_from(status).ok()
}

/// The one split of a line: what stands before the first CR LF of `bytes`, and what stands after it. `None`: no
/// CR LF has come.
fn line_of(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.windows(2).position(|w| w == b"\r\n")?;
    Some((&bytes[..end], &bytes[end + 2..]))
}

/// The lines of a head: each ends before a CR LF, the last at the head's end.
fn lines(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = Some(head);
    std::iter::from_fn(move || {
        let from = rest?;
        let (line, after) = line_of(from).map_or((from, None), |(line, after)| (line, Some(after)));
        rest = after;
        Some(line)
    })
}

/// `bytes` without the blanks and tabs around them: the one padding HTTP allows around a field's value (RFC 9110,
/// 5.5). Every other byte stays, for the reader of the value to refuse.
fn unpadded(mut bytes: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] | [rest @ .., b' ' | b'\t'] = bytes {
        bytes = rest;
    }
    bytes
}

/// The number `digits` write, when they are decimal digits and nothing else and this machine counts to it.
fn number(digits: &[u8]) -> Option<usize> {
    std::str::from_utf8(digits).ok().filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use proofs_host::{Authority, Service};
    use std::net::TcpListener;

    const MAIL: &str = "mail.example";

    fn act() -> Id {
        Id::of(Purpose::new("test.host.act"), &[b"one act".as_slice()])
    }

    /// A port whose one destination leads to `address`.
    fn port(address: SocketAddr, in_the_clear: bool) -> HttpPort {
        let reached = Reached { address: address.into(), look_up: Some("/sent/".to_string()), over_tls: false, leaves_in_the_clear_beyond_this_machine: in_the_clear };
        HttpPort::new(Network { leads_to: [(MAIL.to_string(), reached)].into(), deadline: Duration::from_millis(200), largest_answer: 1_024, ..Network::reaching_nothing() })
    }

    /// A request to the destination as the port is handed it, with a made-up login placed when `placed` names its header.
    fn wire(own: &[(&str, &str)], placed: Option<&str>, payload: &[u8]) -> Vec<u8> {
        let headers = own.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        let header = placed.map(|name| (name.to_string(), b"Bearer stand-in-access-0001".to_vec()));
        let wire = WireRequest { act: act(), number: 0, destination: MAIL.into(), method: "POST".into(), path: "/send".into(), query: Vec::new(), headers, header, payload: payload.to_vec(), is_look_up: false, within_ms: None };
        postcard::to_allocvec(&wire).expect("a wire request encodes: plain data")
    }

    fn failed(outcome: SendOutcome) -> String {
        match outcome {
            SendOutcome::Failed { why } => why,
            _ => panic!("the send ends as failed, before any byte"),
        }
    }

    /// The door "a login never leaves in the clear by default": a request with a placed login, and one that
    /// carries a kept value to an issuer in its body, for a destination led beyond this machine end as failed and
    /// the why names the field that would let them leave; no look-up is made either. The address is one of the
    /// documentation range and the verdict falls before any connect, so no byte leaves this machine. The other
    /// way, the verdict alone: the row that says so, and this machine's loopback with no word, are reached.
    #[test]
    fn a_request_leaves_in_the_clear_for_this_machine_only_unless_the_destinations_row_says_otherwise() {
        let beyond: SocketAddr = "192.0.2.1:80".parse().expect("an address");
        let closed = port(beyond, false);
        for request in [wire(&[], Some("authorization"), b""), wire(&[], None, b"grant_type=refresh_token&refresh_token=stand-in-refresh-0001")] {
            let why = failed(closed.send(act(), &request));
            assert!(why.contains("leaves_in_the_clear_beyond_this_machine"), "{why}");
            assert!(matches!(closed.look_up(act(), &request), LookUp::CannotTell), "no look-up leaves either");
        }
        assert_eq!(port(beyond, true).reached(MAIL).map(|reached| reached.address), Ok(beyond.into()), "the row says so");
        let here: SocketAddr = "127.0.0.1:9".parse().expect("an address");
        assert_eq!(port(here, false).reached(MAIL).map(|reached| reached.address), Ok(here.into()), "this machine, with no word");
    }

    /// The door "the host's own headers are the host's": a request whose own headers name, in any letter case, a
    /// header this port writes or the header its login is placed in ends as failed, the why names the header, and
    /// nobody connects to the service.
    #[test]
    fn a_request_whose_own_headers_name_a_header_the_host_or_the_broker_writes_is_not_sent() {
        let service = TcpListener::bind("127.0.0.1:0").expect("a socket on this machine's loopback");
        service.set_nonblocking(true).expect("a listener that does not wait");
        let port = port(service.local_addr().expect("its address"), false);
        for name in ["HOST", "Content-length", "connection", "Transfer-Encoding", "idempotency-KEY", "Authorization"] {
            let why = failed(port.send(act(), &wire(&[("x-made-up", "one"), (name, "two")], Some("authorization"), b"")));
            assert!(why.contains(&format!("{name:?}")), "{name}: {why}");
        }
        assert!(service.accept().is_err(), "nobody connected");
    }

    /// The door of the one place a request is written: the query is percent-encoded after the path, the headers
    /// follow in the order handed in, and a part that would break its line (a line end in a header's value or in
    /// the path) makes no request at all.
    #[test]
    fn a_request_is_written_in_one_place_and_a_part_that_breaks_its_line_makes_none() {
        let query = [("q".to_string(), "from:ann@mail.example is new".to_string()), ("max".to_string(), "5".to_string())];
        let headers: [(&str, &[u8]); 2] = [("Content-Type", b"application/json"), ("authorization", b"Bearer stand-in-access-0001")];
        let head = head_of("POST", "mail.example", "/messages", &query, &headers, 2).expect("one request");
        let expected = "POST /messages?q=from%3Aann%40mail.example%20is%20new&max=5 HTTP/1.1\r\nHost: mail.example\r\nContent-Length: 2\r\nConnection: close\r\nContent-Type: application/json\r\nauthorization: Bearer stand-in-access-0001\r\n\r\n";
        assert_eq!(std::str::from_utf8(&head), Ok(expected));
        assert!(head_of("POST", "mail.example", "/messages", &[], &[("x-made-up", b"one\r\nx-second: two")], 0).is_none());
        assert!(head_of("GET", "mail.example", "/a HTTP/1.1\r\nx-second: two", &[], &[], 0).is_none());
    }

    /// A socket of this machine's loopback whose every read and write ends by `until`, and its far end.
    fn connected(until: Instant) -> (Bounded, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a socket on this machine's loopback");
        let socket = TcpStream::connect(listener.local_addr().expect("its address")).expect("a connection on this machine");
        (Bounded { socket, until, wrote: false }, listener.accept().expect("the far end").0)
    }

    const HEAD: &[u8] = b"POST /send HTTP/1.1\r\nHost: mail.example\r\nContent-Length: 0\r\n\r\n";

    /// The promise "failed means no byte left, unknown starts at the first write": a deadline that has run out
    /// when the request is to be written, after the connect or after the handshake of a TLS session, ends the
    /// send as failed, and the far side reads no byte of the request.
    #[test]
    fn a_deadline_that_ran_out_before_the_first_write_of_the_request_is_failed_and_no_byte_of_it_leaves() {
        let (mut socket, mut far) = connected(Instant::now());
        assert!(matches!(port(far.local_addr().expect("its address"), false).dispatch(&mut socket, None, "POST", HEAD, b""), Err(Lost::BeforeAnyByte(_))), "in the clear");
        drop(socket);
        let mut heard = Vec::new();
        far.read_to_end(&mut heard).expect("the far end reads until the close");
        assert!(heard.is_empty(), "the far end read {} bytes", heard.len());

        let authority = Authority::new();
        let service = Service::start_over_tls(Vec::new(), authority.certificate_for(MAIL));
        let reached = Reached { address: service.address().into(), look_up: None, over_tls: true, leaves_in_the_clear_beyond_this_machine: false };
        let port = HttpPort::new(Network { leads_to: [(MAIL.to_string(), reached)].into(), deadline: Duration::from_secs(10), largest_answer: 1_024, more_trusted_roots: vec![authority.root()], ..Network::reaching_nothing() });
        let mut socket = Bounded { socket: TcpStream::connect(service.address()).expect("a connection"), until: Instant::now() + Duration::from_secs(10), wrote: false };
        let mut session = port.session(MAIL).expect("this host's side of a session");
        while session.is_handshaking() {
            session.complete_io(&mut socket).expect("the handshake ends well");
        }
        socket.until = Instant::now();
        assert!(matches!(port.dispatch(&mut socket, Some(&mut session), "POST", HEAD, b""), Err(Lost::BeforeAnyByte(_))), "between the handshake and the dispatch");
        drop((session, socket));
        drop(service);
    }

    /// A far side in memory: it takes what is written, hands out `answer` as fast as it is asked, then closes; it
    /// records how many bytes each read asked for.
    struct Far {
        answer: Vec<u8>,
        asked: Vec<usize>,
    }

    impl Read for Far {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.asked.push(buffer.len());
            let n = buffer.len().min(self.answer.len());
            buffer[..n].copy_from_slice(&self.answer[..n]);
            self.answer.drain(..n);
            Ok(n)
        }
    }

    impl Write for Far {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The promise of [`Network::largest_answer`], "the most bytes of one answer that are read": no read asks the
    /// far side for more than is still allowed. An answer with no length that fills the bound is kept whole when
    /// the far side has closed there, and is "unknown" when one more byte comes: that one byte is the only one
    /// asked for beyond the bound.
    #[test]
    fn no_read_of_an_answer_asks_for_more_bytes_than_the_largest_answer_still_allows() {
        let (largest, head) = (1_024, b"HTTP/1.1 200 -\r\n\r\n");
        for (beyond, whole) in [(0, true), (1, false), (5_000, false)] {
            let mut far = Far { answer: [head.as_slice(), &vec![b'a'; largest - head.len() + beyond]].concat(), asked: Vec::new() };
            let answer = port("127.0.0.1:9".parse().expect("an address"), false).exchange(&mut far, "POST", HEAD, b"");
            assert_eq!(answer.is_ok(), whole, "{beyond} bytes beyond the largest answer");
            let mut allowed = largest;
            for asked in far.asked {
                assert!(asked <= allowed.max(1), "a read asked for {asked} bytes with {allowed} still allowed ({beyond} beyond)");
                allowed = allowed.saturating_sub(asked);
            }
        }
    }

    /// The other half of the same promise: the one byte beyond the bound is asked for only of an answer that
    /// names no length. A chunked answer that fills the bound before its last chunk, and a head that fills it
    /// before its end, are "unknown" with the bound's bytes read and no byte more asked for.
    #[test]
    fn an_answer_that_is_not_whole_at_the_bound_and_does_not_end_at_the_close_is_asked_for_no_byte_more() {
        for unfinished in [chunked("1\r\na\r\n"), "HTTP/1.1 200 -\r\nX-Made-Up: one".to_string()] {
            let mut port = port("127.0.0.1:9".parse().expect("an address"), false);
            port.network.largest_answer = unfinished.len();
            let mut far = Far { answer: [unfinished.as_bytes(), b"x"].concat(), asked: Vec::new() };
            assert!(port.exchange(&mut far, "POST", HEAD, b"").is_err(), "{unfinished:?} is no whole answer");
            assert_eq!(far.asked, [unfinished.len()], "{unfinished:?}");
        }
    }

    /// What the port reads of `written` as the answer to a request of `method`: the status and the body, when it
    /// is a whole answer.
    fn read_as_the_answer_to(method: &str, written: impl AsRef<[u8]>) -> Option<(u16, Vec<u8>)> {
        let mut far = Far { answer: written.as_ref().to_vec(), asked: Vec::new() };
        let answer = port("127.0.0.1:9".parse().expect("an address"), false).exchange(&mut far, method, HEAD, b"");
        answer.ok().map(|answer| (answer.status, answer.body))
    }

    /// The door of HTTP's answers with no body: an answer to HEAD, and an answer 204 or 304, is whole at the end
    /// of its head whatever length or coding its headers name (they describe the body another request would be
    /// answered with); an interim answer (1xx) is no answer of the request, and the one after it is. The same
    /// head as the answer to a GET names a body that did not come: unknown.
    #[test]
    fn an_answer_to_head_and_an_answer_204_or_304_is_whole_without_a_body_and_an_interim_answer_is_passed_over() {
        let sized = "HTTP/1.1 200 -\r\nContent-Length: 10\r\n\r\n";
        assert_eq!(read_as_the_answer_to("HEAD", sized), Some((200, Vec::new())));
        assert_eq!(read_as_the_answer_to("HEAD", "HTTP/1.1 200 -\r\nTransfer-Encoding: chunked\r\nContent-Encoding: gzip\r\n\r\n"), Some((200, Vec::new())));
        assert_eq!(read_as_the_answer_to("GET", sized), None, "a body that did not come");
        for status in [204, 304] {
            assert_eq!(read_as_the_answer_to("POST", &format!("HTTP/1.1 {status} -\r\nContent-Length: 10\r\n\r\n")), Some((status, Vec::new())));
        }
        let after_two_interim = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </made-up>\r\n\r\nHTTP/1.1 201 -\r\nContent-Length: 6\r\n\r\nqueued";
        assert_eq!(read_as_the_answer_to("POST", after_two_interim), Some((201, b"queued".to_vec())));
        assert_eq!(read_as_the_answer_to("POST", "HTTP/1.1 100 Continue\r\n\r\n"), None, "an interim answer alone is no answer");
    }

    /// The door "two lengths that differ are no length": an answer whose head names two lengths that differ is
    /// no whole answer in either order, where the later one won; the same length named twice is that length.
    #[test]
    fn an_answer_that_names_two_lengths_that_differ_is_no_answer_and_one_length_named_twice_is_read() {
        for (first, second) in [(6, 3), (3, 6)] {
            let two_ends = format!("HTTP/1.1 200 -\r\nContent-Length: {first}\r\nContent-Length: {second}\r\n\r\nqueued");
            assert_eq!(read_as_the_answer_to("GET", &two_ends), None, "{first} then {second}");
        }
        let twice = "HTTP/1.1 200 -\r\nContent-Length: 6\r\ncontent-length: 06\r\n\r\nqueued";
        assert_eq!(read_as_the_answer_to("GET", twice), Some((200, b"queued".to_vec())));
    }

    /// The door "a field that says nothing of the answer's end is bytes": an answer with a field whose value is
    /// no text (HTTP lets a value hold any byte above the controls) is whole as the same answer without it,
    /// with no body, with a length and chunked. The status and a length are digits and nothing else.
    #[test]
    fn a_field_whose_value_is_no_text_refuses_no_answer_and_a_status_or_length_is_digits_alone() {
        let with_no_text = |lines: &str, body: &str| [b"HTTP/1.1 200 \xfc\r\nX-Made-Up: \xff\xfe\r\n".as_slice(), lines.as_bytes(), b"\r\n", body.as_bytes()].concat();
        assert_eq!(read_as_the_answer_to("HEAD", with_no_text("", "")), Some((200, Vec::new())));
        assert_eq!(read_as_the_answer_to("GET", with_no_text("Content-Length: 6\r\n", "queued")), Some((200, b"queued".to_vec())));
        assert_eq!(read_as_the_answer_to("GET", with_no_text("Transfer-Encoding: chunked\r\n", "6\r\nqueued\r\n0\r\n\r\n")), Some((200, b"queued".to_vec())));
        assert_eq!(read_as_the_answer_to("GET", with_no_text("Content-Encoding: gzip\r\nContent-Length: 6\r\n", "queued")), None, "a content coding is still refused");
        assert_eq!(read_as_the_answer_to("GET", "HTTP/1.1 200 -\r\nContent-Length: +6\r\n\r\nqueued"), None, "a length with a sign");
        assert_eq!(read_as_the_answer_to("GET", "HTTP/1.1 +200 -\r\nContent-Length: 6\r\n\r\nqueued"), None, "a status with a sign");
    }

    /// The door "what is no HTTP answer is no answer": a head whose first line is not an HTTP version, a blank and
    /// a status of three digits is read as nothing, whatever the lines after it say and whatever the request's
    /// method; no framing rule is applied to it. The reason after the status may be left out.
    ///
    /// The versions the reader takes are exactly two, `HTTP/1.0` and `HTTP/1.1`: the port writes HTTP/1.1 on a
    /// connection it closes after one request, and an answer that names any other version on that wire
    /// (`HTTP/0.9`, `HTTP/1.2`, `HTTP/2.0`, `HTTP/3.0`) is no answer to it. Tolerated beyond the grammar of RFC
    /// 9112, 4: the blank behind the status may be left out when no reason follows.
    #[test]
    fn a_head_that_starts_with_no_http_version_and_status_of_three_digits_is_no_answer() {
        let other_versions = ["HTTP/0.9 200 -", "HTTP/1.2 200 -", "HTTP/2.0 200 ", "HTTP/2 200", "HTTP/3.0 200 -", "HTTP/9.9 200 -", "HTTP/11.1 200 -"];
        let no_first_line = ["\u{ff} 200 -", "ICY 200 OK", "http/1.1 200 -", "HTTP/1 200 -", "HTTP/1.1  200 -", "HTTP/1.1 20 -", "HTTP/1.1 2000 -", "HTTP/1.1 200-", "HTTP/1.1 2x0 -", "HTTP/1.1"];
        for first_line in no_first_line.into_iter().chain(other_versions) {
            for method in ["GET", "HEAD"] {
                let written = [first_line.as_bytes(), b"\r\nContent-Length: 0\r\n\r\n"].concat();
                assert_eq!(read_as_the_answer_to(method, written), None, "{first_line:?} to {method}");
            }
        }
        assert_eq!(read_as_the_answer_to("GET", b"\xff 200 -\r\nContent-Length: 0\r\n\r\n"), None, "a first line that is no text");
        for first_line in ["HTTP/1.1 200 -", "HTTP/1.1 200 ", "HTTP/1.1 200", "HTTP/1.0 200 OK", "HTTP/1.0 200"] {
            assert_eq!(read_as_the_answer_to("GET", format!("{first_line}\r\nContent-Length: 0\r\n\r\n")), Some((200, Vec::new())), "{first_line:?}");
        }
    }

    /// The door "a reason is a tab, a blank, a visible character or a byte above ASCII" (RFC 9112, 4): a carriage
    /// return alone, or any other control byte, in the reason behind the status makes the head no answer, though
    /// the reason is dropped unread. A reason of the bytes the grammar allows, and no reason, are read.
    #[test]
    fn a_control_byte_in_the_reason_behind_the_status_makes_the_head_no_answer() {
        assert_eq!(status_of(b"HTTP/1.1 200 a\rb"), None, "a carriage return alone");
        for other in [b'\r', b'\n', 0, 0x0b, 0x0c, 0x1b, 0x7f] {
            let written = [b"HTTP/1.1 200 a".as_slice(), &[other], b"b\r\nContent-Length: 0\r\n\r\n"].concat();
            assert_eq!(read_as_the_answer_to("GET", written), None, "the byte {other:#04x} in the reason");
        }
        for reason in [b"".as_slice(), b" ", b" Not\tFound ~!", b" \x80\xfc\xff"] {
            assert_eq!(status_of(&[b"HTTP/1.1 404".as_slice(), reason].concat()), Some(404), "{reason:?}");
        }
    }

    /// The door "a status is a number from 100 to 599" (RFC 9110, 15): three digits that write a number below 100
    /// or above 599 name no status, and the head is no answer, for every method.
    #[test]
    fn a_status_below_100_or_above_599_makes_the_head_no_answer() {
        assert_eq!(read_as_the_answer_to("HEAD", "HTTP/1.1 099 -\r\n\r\n"), None);
        for status in ["000", "099", "600", "999"] {
            for method in ["GET", "HEAD"] {
                assert_eq!(read_as_the_answer_to(method, format!("HTTP/1.1 {status} -\r\nContent-Length: 0\r\n\r\n")), None, "{status} to {method}");
            }
        }
        for status in [200, 599] {
            assert_eq!(read_as_the_answer_to("GET", format!("HTTP/1.1 {status} -\r\nContent-Length: 0\r\n\r\n")), Some((status, Vec::new())));
        }
    }

    /// The door "a length is digits alone, apart from HTTP's padding": around the value of a field that says where
    /// the answer ends only blanks and tabs are passed over (RFC 9110, 5.5). A form feed, a vertical tab or a
    /// carriage return alone beside the digits or the coding's name makes the head no answer.
    #[test]
    fn around_a_length_or_a_coding_only_blanks_and_tabs_are_passed_over() {
        assert_eq!(read_as_the_answer_to("GET", "HTTP/1.1 200 -\r\nContent-Length:\t 6 \t\r\n\r\nqueued"), Some((200, b"queued".to_vec())));
        assert_eq!(read_as_the_answer_to("GET", "HTTP/1.1 200 -\r\nTransfer-Encoding:\tchunked \r\n\r\n0\r\n\r\n"), Some((200, Vec::new())));
        assert_eq!(read_as_the_answer_to("GET", b"HTTP/1.1 200 -\r\nContent-Length: \x0c0\r\n\r\n"), None, "a form feed before a length");
        for other in ["\u{c}", "\u{b}", "\r", "\n"] {
            for field in [format!("Content-Length: {other}0"), format!("Content-Length: 0{other}"), format!("Transfer-Encoding: {other}chunked"), format!("Transfer-Encoding: chunked{other}")] {
                assert_eq!(read_as_the_answer_to("GET", format!("HTTP/1.1 200 -\r\n{field}\r\n\r\n0\r\n\r\n")), None, "{field:?}");
            }
        }
    }

    /// The door "a head is fields and nothing else": a line behind an answer's first line that is no field (no
    /// colon, a name that is no token, a folded line, a control byte in the value) makes the head no answer, as a
    /// line after a last chunk does; so no length or coding written in a way this port does not read is passed
    /// over unseen. It holds for an answer with no body and for an interim answer too.
    ///
    /// A folded line (a line that goes on behind a line end and a blank or a tab) is refused knowingly, short of
    /// RFC 9112, 5.2, which asks a reader to take the fold as blanks: this port sends to services, not through
    /// proxies, and no sender may fold since RFC 7230. A far side that folds is "unknown".
    #[test]
    fn a_line_of_an_answers_head_that_is_no_field_makes_it_no_answer() {
        for line in ["not-a-field", "Content-Length : 0", " Content-Length: 0", "\u{c}Content-Length: 0", ": one", "X Made Up: one", "X-Made-Up: o\u{0}ne", "X-Made-Up: one\r\n folded"] {
            for method in ["GET", "HEAD"] {
                assert_eq!(read_as_the_answer_to(method, format!("HTTP/1.1 200 -\r\n{line}\r\nContent-Length: 0\r\n\r\n")), None, "{line:?} to {method}");
            }
            assert_eq!(read_as_the_answer_to("GET", format!("HTTP/1.1 100 Continue\r\n{line}\r\n\r\nHTTP/1.1 200 -\r\nContent-Length: 0\r\n\r\n")), None, "{line:?} in an interim answer");
        }
        for folded in ["HTTP/1.1 200 OK\r\nX: a\r\n b\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nX: a\r\n\tb\r\n\r\n"] {
            assert_eq!(read_as_the_answer_to("HEAD", folded), None, "a folded line is not unfolded: {folded:?}");
        }
        assert_eq!(read_as_the_answer_to("GET", "HTTP/1.1 200 -\r\nX-Made-Up:\r\nContent-Length: 0\r\n\r\n"), Some((200, Vec::new())), "an empty value is a field's");
    }

    /// The door "a chunk's extension is read as the grammar writes it" (RFC 9112, 7.1.1): behind a chunk's size
    /// stand extensions, each a ";", a name that is a token and, behind a "=", a value that is a token or a quoted
    /// string, with blanks and tabs around the ";" and the "="; anything else on the size line makes the bytes no
    /// chunked body, with ONE exception that is kept knowingly: blanks and tabs that end the size line, behind the
    /// size or behind its last extension, are passed over, as far sides pad a size with them (the grammar writes
    /// none there). A ";" inside a quoted value ends nothing.
    #[test]
    fn a_chunks_extension_is_read_past_as_the_grammar_allows_and_nothing_else() {
        for as_allowed in ["6;made-up", "6;made-up=1", "6 ;\tmade-up = one;second", "6;made-up=\"a;b \\\" c\" ; second=2 ", "6;a=\"\";b"] {
            assert_eq!(unchunked(format!("{as_allowed}\r\nqueued\r\n0\r\n\r\n").as_bytes(), 1_000), Ok(Some(b"queued".to_vec())), "{as_allowed:?}");
        }
        for other in ["6;", "6;;a", "6;=1", "6;made up", "6;made-up=", "6;made-up=\"open", "6;made-up=\"a\"b", "6;made-up=\"a\\", "6 made-up", "6;made-up=\u{1}", "6;\"quoted\"", "6;made-up=\"\u{7f}\"", "6,6", "6;a\rb"] {
            assert_eq!(unchunked(format!("{other}\r\nqueued\r\n0\r\n\r\n").as_bytes(), 1_000), Err(NO_CHUNK_EXTENSION), "{other:?}");
            assert_eq!(read_as_the_answer_to("POST", chunked(&format!("{other}\r\nqueued\r\n0\r\n\r\n"))), None, "{other:?}");
        }
        assert_eq!(unchunked(b"6\r\nqueued\r\n0;made-up=\x01\r\n\r\n", 1_000), Err(NO_CHUNK_EXTENSION), "the last chunk's extension is read the same way");
        for padded in [b"0;a=1 \r\n\r\n".as_slice(), b"0 \t\r\n\r\n", b"0;a \t\r\n\r\n", b"0;a=\"b\"\t\r\n\r\n"] {
            assert_eq!(unchunked(padded, 1_000), Ok(Some(Vec::new())), "blanks and tabs that end a size line are passed over");
        }
    }

    fn chunked(coded: &str) -> String {
        format!("HTTP/1.1 200 -\r\nTransfer-Encoding: chunked\r\n\r\n{coded}")
    }

    /// The door of an answer in the transfer coding "chunked": its chunks are joined to one body, whatever the
    /// letter case of a size, with a chunk's extension and the trailers read and dropped, and the coding wins
    /// over a length the head names beside it. A malformed one is no answer at all: no part of a body is handed
    /// on. Every other transfer coding stays refused.
    #[test]
    fn a_chunked_answer_is_read_whole_and_a_malformed_one_or_another_coding_is_no_answer() {
        assert_eq!(read_as_the_answer_to("POST", &chunked("6\r\nqueued\r\n0\r\n\r\n")), Some((200, b"queued".to_vec())));
        let in_parts = "3\r\nque\r\nb;made-up=1\r\nued as 7 on\r\nA\r\n a Tuesday\r\n0\r\nX-Made-Up: one\r\nX-Second: two\r\n\r\n";
        assert_eq!(read_as_the_answer_to("POST", &chunked(in_parts)), Some((200, b"queued as 7 on a Tuesday".to_vec())));
        assert_eq!(read_as_the_answer_to("POST", &chunked("0\r\n\r\n")), Some((200, Vec::new())), "no chunk but the last");
        let beside_a_length = "HTTP/1.1 200 -\r\nContent-Length: 2\r\ntransfer-encoding: Chunked\r\n\r\n6\r\nqueued\r\n0\r\n\r\n";
        assert_eq!(read_as_the_answer_to("POST", beside_a_length), Some((200, b"queued".to_vec())));
        for beside in ["Transfer-Encoding: chunked\r\nContent-Length: nope", "Content-Length: 99999999999999999999999999\r\nTransfer-Encoding: chunked"] {
            let no_length_read = format!("HTTP/1.1 200 -\r\n{beside}\r\n\r\n0\r\n\r\n");
            assert_eq!(read_as_the_answer_to("POST", &no_length_read), Some((200, Vec::new())), "{beside:?}: a length beside the coding is not read");
        }
        for (what, coded) in [
            ("a chunk longer than its size line says", "3\r\nqueued\r\n0\r\n\r\n"),
            ("a chunk shorter than its size line says", "7\r\nqueued\r\n0\r\n\r\n"),
            ("a size that is no hex number", "six\r\nqueued\r\n0\r\n\r\n"),
            ("a size with a sign", "+6\r\nqueued\r\n0\r\n\r\n"),
            ("a size after a blank", " 6\r\nqueued\r\n0\r\n\r\n"),
            ("a size after a tab", "\t6\r\nqueued\r\n0\r\n\r\n"),
            ("a size before a line feed alone", "6\n\r\nqueued\r\n0\r\n\r\n"),
            ("a last chunk's size after a blank", "6\r\nqueued\r\n 0\r\n\r\n"),
            ("no size", "\r\nqueued\r\n0\r\n\r\n"),
            ("a size no machine counts to", "fffffffffffffffff\r\nqueued\r\n0\r\n\r\n"),
            ("a size beyond the largest answer", "fffff\r\nqueued\r\n0\r\n\r\n"),
            ("cut in the middle of a chunk", "6\r\nque"),
            ("cut before the last chunk", "6\r\nqueued\r\n"),
            ("cut inside the trailers", "6\r\nqueued\r\n0\r\nX-Made-Up: one\r\n"),
            ("a line after the last chunk with no colon", "6\r\nqueued\r\n0\r\nnot-a-field\r\n\r\n"),
            ("a trailer with no name", "6\r\nqueued\r\n0\r\n: one\r\n\r\n"),
            ("a trailer whose name holds a blank", "6\r\nqueued\r\n0\r\nX Made Up: one\r\n\r\n"),
            ("a trailer whose value holds a control byte", "6\r\nqueued\r\n0\r\nX-Made-Up: o\u{0}ne\r\n\r\n"),
        ] {
            assert_eq!(read_as_the_answer_to("POST", &chunked(coded)), None, "{what}");
        }
        // A chunk that says it ends beyond the bound is refused at its size line: the far side has more to
        // give, and after the read that brought the size line it is asked for nothing.
        let mut far = Far { answer: [chunked("fffff\r\n").as_bytes(), &[b'a'; 5_000]].concat(), asked: Vec::new() };
        assert!(port("127.0.0.1:9".parse().expect("an address"), false).exchange(&mut far, "POST", HEAD, b"").is_err());
        assert_eq!((far.asked.len(), far.answer.is_empty()), (1, false), "one read, and bytes the far side still holds");
        // Each malformed body is refused for its own reason, and a body that is not whole yet is none of them.
        assert_eq!(unchunked(b"7\r\nqueued\r\n0\r\n\r\n", 1_000), Err(CHUNK_LIES));
        assert_eq!(unchunked(b"3\r\nqueued\r\n0\r\n\r\n", 1_000), Err(CHUNK_LIES));
        assert_eq!(unchunked(b"six\r\nqueued\r\n0\r\n\r\n", 1_000), Err(NO_HEX_SIZE));
        assert_eq!(unchunked(b" 6\r\nqueued\r\n0\r\n\r\n", 1_000), Err(NO_HEX_SIZE));
        assert_eq!(unchunked(b"6 \t;made-up=1\r\nqueued\r\n0 \r\n\r\n", 1_000), Ok(Some(b"queued".to_vec())), "blanks after the size");
        assert_eq!(unchunked(b"6\r\nqueued\r\n0\r\nnot-a-field\r\n\r\n", 1_000), Err(TRAILER_IS_NO_FIELD));
        assert_eq!(unchunked(b"0\r\nX-Made-Up:\r\nX-Second: \xff\tone\r\n\r\n", 1_000), Ok(Some(Vec::new())), "an empty value, and bytes that are no text, are a field's");
        assert_eq!(unchunked(b"3e9\r\nque", 1_000), Err(CHUNK_BEYOND_THE_BOUND), "a chunk of 1,001 bytes, refused at its size line");
        assert_eq!(unchunked(b"3e1\r\nque", 1_000), Ok(None), "a chunk that ends at the bound with its line end");
        assert_eq!(unchunked(b"6\r\nqueued\r\n0\r\nX-Made-Up: one\r\n", 1_000), Ok(None));
        // An answer comes in as many reads as the far side likes: whatever part of a chunked body has come, it
        // is "not yet" until its last byte, never whole and never refused; a malformed one is whole at no point.
        let whole = in_parts.as_bytes();
        for come in 0..whole.len() {
            assert_eq!(unchunked(&whole[..come], 1_000), Ok(None), "after {come} bytes");
        }
        assert_eq!(unchunked(whole, 1_000), Ok(Some(b"queued as 7 on a Tuesday".to_vec())));
        for malformed in ["7\r\nqueued\r\n0\r\n\r\n", "six\r\nqueued\r\n0\r\n\r\n", "6\r\nqueued\r\n0\r\nX-Made-Up: one\r\n"] {
            for come in 0..=malformed.len() {
                assert!(!matches!(unchunked(&malformed.as_bytes()[..come], 1_000), Ok(Some(_))), "{malformed:?} after {come} bytes");
            }
        }
        for coding in ["gzip", "gzip, chunked", "chunked\r\nTransfer-Encoding: chunked"] {
            let coded = format!("HTTP/1.1 200 -\r\nTransfer-Encoding: {coding}\r\n\r\n6\r\nqueued\r\n0\r\n\r\n");
            assert_eq!(read_as_the_answer_to("POST", &coded), None, "{coding}");
        }
    }

    /// The door of the two resolvers. The fixed one gives the addresses handed in for a name, in their order, at
    /// the row's port, and none for a name it was not handed. This machine's reads an address written in the
    /// place of a name as it is: the standard library asks nobody for it, so this test asks no resolver.
    #[test]
    fn the_fixed_resolver_knows_the_names_handed_in_and_this_machines_reads_an_address_as_it_is() {
        let (first, second): (IpAddr, IpAddr) = ("127.0.0.2".parse().expect("an address"), "127.0.0.1".parse().expect("an address"));
        let fixed = Resolver::Fixed([(MAIL.to_string(), vec![first, second])].into());
        assert_eq!(fixed.addresses(MAIL, 443), [SocketAddr::new(first, 443), SocketAddr::new(second, 443)]);
        assert!(fixed.addresses("other.example", 443).is_empty());
        assert!(matches!(Network::reaching_nothing().resolver, Resolver::Fixed(names) if names.is_empty()), "a network that reaches nothing resolves nothing");
        assert_eq!(Resolver::OfThisMachine.addresses("127.0.0.1", 443), [SocketAddr::new(second, 443)]);
    }
}
