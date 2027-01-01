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

#[cfg(not(target_os = "linux"))]
mod connect;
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
    /// What a native builder's named send may do ([`crate::native_serving`]); none: no send here is one.
    native: Option<Arc<crate::native_serving::NativeServing>>,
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

/// Captured before handing anything to another thread. Direct, non-Gate calls
/// still have their own stop handle. A Gate call can never shed its authority.
#[derive(Clone)]
pub(super) struct WorkerPermit {
    grant: Option<core_gate::effect::SendPermit>,
    stop: core_gate::effect::Cancellation,
}

impl WorkerPermit {
    pub(super) fn send(&self, port: &dyn OutsidePort, act: Id, request: &[u8]) -> SendOutcome {
        self.run(|| port.send(act, request))
            .filter(|_| self.in_flight_live())
            .unwrap_or(SendOutcome::Unknown)
    }

    pub(super) fn capture() -> Self {
        let grant = core_gate::effect::SendPermit::current();
        let stop = grant
            .as_ref()
            .map_or_else(core_gate::effect::Cancellation::open, |p| p.cancellation());
        Self { grant, stop }
    }

    pub(super) fn live(&self) -> bool {
        !self.stop.stopped() && self.grant.as_ref().is_none_or(|p| p.valid())
    }

    pub(super) fn in_flight_live(&self) -> bool {
        !self.stop.stopped() && self.grant.as_ref().is_none_or(|p| p.in_flight_valid())
    }

    pub(super) fn authority(&self) -> Option<core_gate::effect::AuthorityGuard> {
        self.grant.as_ref().map(|p| p.authority())
    }

    pub(super) fn run<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        if self.stop.stopped() {
            return None;
        }
        match &self.grant {
            Some(p) => p.dispatch(f).ok(),
            None => Some(f()),
        }
    }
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

// Serialize the syscall itself, never the subsequent readiness wait. Capture
// errno inside the callback: releasing the witness may make other system calls.
fn at_socket<T>(op: impl FnOnce() -> T) -> std::io::Result<T> {
    match core_gate::effect::SendPermit::current() {
        Some(permit) => permit
            .present(op)
            .ok_or(std::io::ErrorKind::PermissionDenied.into()),
        None => Ok(op()),
    }
}

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.socket.set_write_timeout(Some(self.left()?))?;
        at_socket(|| {
            self.wrote = true;
            self.socket.write(bytes)
        })?
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.socket.flush()
    }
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

/// The `Host` of a request to `endpoint`: the authority of its URL as the URL is written (RFC 9112,
/// 3.2), the host with its port when the URL names one, that is another than its scheme's own.
fn host_header(endpoint: &Endpoint) -> String {
    let own = if endpoint.tls { 443 } else { 80 };
    let host = endpoint.host.as_str();
    let without = host
        .strip_suffix(&format!(":{own}"))
        .filter(|_| endpoint.port == own);
    without.unwrap_or(host).to_string()
}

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
            native: None,
            duplex: duplex::Pool::new(),
        }
    }

    /// This port, a native builder's named send bound to its own effect as `native` admits it: told by the program
    /// that opens the host alone, never by a request.
    pub fn with_native(
        self,
        native: Option<Arc<crate::native_serving::NativeServing>>,
    ) -> HttpPort {
        HttpPort { native, ..self }
    }

    /// What the send under `sent_under` is to this port, and whether it may leave now.
    fn admitted(&self, sent_under: Id) -> crate::native_serving::Admission {
        match &self.native {
            Some(native) => native.admit_send(sent_under),
            None => crate::native_serving::Admission::Ordinary,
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
        // Same interruptible connect and shutdown hook as named sends.
        let permit = WorkerPermit::capture();
        let (socket, _line) = named::connected(&permit, destination, &addresses, until)?;
        let mut socket = Bounded { socket, until, wrote: false };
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
    fn serialized_egress(&self) -> bool {
        true
    }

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
        use crate::native_serving::Admission;
        match self.admitted(sent_under) {
            Admission::Ordinary => {}
            Admission::Native(permit) => {
                return Ok(named::start_under(
                    permit, self, endpoint, sent_under, wire_bytes,
                ));
            }
            Admission::Refused(why) => return Ok(named::refused(why)),
        }
        Ok(named::start(self, endpoint, sent_under, wire_bytes))
    }

    fn observes_vault(&self) -> bool {
        self.native.is_some()
    }

    fn observe_vault(&self, read: &core_gate::types::ReadState) {
        if let Some(native) = &self.native {
            native.observe(read);
        }
    }

    fn on_tick(&self, read: &core_gate::types::ReadState) {
        self.observe_vault(read);
    }

    fn meter_quote(
        &self,
        read: &core_gate::types::ReadState,
        call: core_gate::types::CallId,
        person: Id,
        place: core_rows::scope::Place,
        _operation: Option<&core_base::register::Name>,
        request: &[u8],
        _now: core_rows::scope::Moment,
    ) -> Result<core_gate::meter::Quote, Refusal> {
        let none = || {
            let word = core_gate::words::NOT_AVAILABLE_HERE;
            Refusal::new(word, "this port provides no metering quote")
        };
        let native = self.native.as_ref().ok_or_else(none)?;
        native.quote(read, call, person, place, request)
    }

    fn connect(
        &self,
        endpoint: &Endpoint,
        generation: u64,
        sent_under: Id,
        max_message_bytes: usize,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn DuplexConnection>, Refusal> {
        use crate::native_serving::Admission;
        // A connection that outlives one send cannot stop with a native builder's win: such a send leaves by
        // `start_named`, where its frame allows that, or not at all.
        if !matches!(self.admitted(sent_under), Admission::Ordinary) {
            let why = "no duplex connection stops with a native builder's win";
            return Err(Refusal::new(core_gate::words::NOT_AVAILABLE_HERE, why));
        }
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
mod read_floor_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use proofs_host::{Authority, Service};
    use std::net::TcpListener;

    const MAIL: &str = "mail.example";
    const NOWHERE: &str = "127.0.0.1:9";

    fn act() -> Id {
        Id::of(Purpose::new("test.host.act"), &[b"one act"])
    }

    /// A port whose one destination leads to `address`.
    fn port(address: SocketAddr, in_the_clear: bool) -> HttpPort {
        let reached = Reached {
            address: address.into(),
            look_up: Some("/sent/".into()),
            over_tls: false,
            leaves_in_the_clear_beyond_this_machine: in_the_clear,
        };
        HttpPort::new(Network {
            leads_to: [(MAIL.to_string(), reached)].into(),
            deadline: Duration::from_millis(200),
            largest_answer: 1_024,
            ..Network::reaching_nothing()
        })
    }

    fn failed(port: &HttpPort, own: &[(&str, &str)], placed: bool, payload: &[u8]) -> String {
        let headers = own.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        let header = placed.then(|| ("authorization".to_string(), b"Bearer stand-in".to_vec()));
        let (destination, method, path) = (MAIL.into(), "POST".into(), "/send".into());
        let wire = WireRequest { act: act(), number: 0, destination, method, path, query: Vec::new(), headers, header, payload: payload.to_vec(), is_look_up: false, within_ms: None };
        let wire = postcard::to_allocvec(&wire).unwrap();
        assert!(matches!(port.look_up(act(), &wire), LookUp::CannotTell));
        match port.send(act(), &wire) {
            SendOutcome::Failed { why } => why,
            _ => panic!("the send ends before any byte"),
        }
    }

    // Guards against an own header in another case displacing a header the host writes.
    #[test]
    fn an_own_header_naming_a_written_header_in_any_case_is_not_sent() {
        let port = port(NOWHERE.parse().unwrap(), false);
        for name in ["AUTHORIZATION", "HOST"] {
            let headers = vec![(name.to_string(), "two".to_string())];
            let header = Some(("authorization".to_string(), b"Bearer stand-in".to_vec()));
            let wire = WireRequest { act: act(), number: 0, destination: MAIL.into(), method: "POST".into(), path: "/send".into(), query: Vec::new(), headers, header, payload: Vec::new(), is_look_up: false, within_ms: None };
            let wire = postcard::to_allocvec(&wire).unwrap();
            match port.send(act(), &wire) {
                SendOutcome::Failed { why } => assert!(why.contains(&format!("{name:?}")), "{name}: {why}"),
                other => panic!("{name}: the send ends as failed, before any byte: {other:?}"),
            }
        }
    }

    /// A login, and a kept value in a body, leave in the clear for this machine alone, unless the destination's row says
    /// otherwise; a request whose own headers name one that the host or the broker writes is not sent.
    #[test]
    fn a_request_leaves_in_the_clear_for_this_machine_only_unless_the_destinations_row_says_otherwise() {
        let beyond: SocketAddr = "192.0.2.1:80".parse().unwrap();
        for (placed, payload) in [(true, &b""[..]), (false, b"refresh_token=stand-in")] {
            let why = failed(&port(beyond, false), &[], placed, payload);
            assert!(why.contains("leaves_in_the_clear_beyond_this_machine"), "{why}");
        }
        let here: SocketAddr = NOWHERE.parse().unwrap();
        for (address, says) in [(beyond, true), (here, false)] {
            let port = port(address, says);
            assert_eq!(port.reached(MAIL).map(|reached| reached.address), Ok(address.into()));
        }
        let service = TcpListener::bind("127.0.0.1:0").unwrap();
        service.set_nonblocking(true).unwrap();
        let port = port(service.local_addr().unwrap(), false);
        for name in ["HOST", "Content-length", "connection", "Transfer-Encoding", "idempotency-KEY", "Authorization"] {
            let why = failed(&port, &[("x-made-up", "one"), (name, "two")], true, b"");
            assert!(why.contains(&format!("{name:?}")), "{why}");
        }
        while let Ok((mut asked, _)) = service.accept() {
            // The look-ups connect; a send does not.
            let mut line = [0; 4];
            asked.read_exact(&mut line).unwrap();
            assert_eq!(&line, b"GET ");
        }
    }

    /// A request is written with its query encoded and its headers in their order; a part that would break its line makes
    /// none.
    #[test]
    fn a_request_is_written_in_one_place_and_a_part_that_breaks_its_line_makes_none() {
        let query = [("q".to_string(), "from:ann@mail.example is new".to_string()), ("max".to_string(), "5".to_string())];
        let headers: [(&str, &[u8]); 2] = [("Content-Type", b"text/plain"), ("authorization", b"Bearer one")];
        let head = head_of("POST", MAIL, "/messages", &query, &headers, 2).unwrap();
        let expected = "POST /messages?q=from%3Aann%40mail.example%20is%20new&max=5 HTTP/1.1\r\nHost: mail.example\r\nContent-Length: 2\r\nConnection: close\r\nContent-Type: text/plain\r\nauthorization: Bearer one\r\n\r\n";
        assert_eq!(std::str::from_utf8(&head), Ok(expected));
        assert!(head_of("POST", MAIL, "/", &[], &[("x-made-up", b"one\r\nx-second: two")], 0).is_none());
        assert!(head_of("GET", MAIL, "/a HTTP/1.1\r\nx-second: two", &[], &[], 0).is_none());
    }

    /// The port a native builder's sends go through starts none it was shown no kept intent of: neither by a request of
    /// its own nor over a connection that outlives it.
    #[test]
    fn a_send_with_no_kept_intent_leaves_neither_by_a_request_nor_over_a_connection() {
        use core_gate::host::named::{End, Event};
        use core_pack_api::decls::setting::Value;
        let nowhere = std::path::PathBuf::new;
        let scope = crate::outside::local_scope::LocalScope {
            machine: act(),
            place: core_rows::scope::Place::whole_world(act()),
            room: act(),
            lead: act(),
            mirror: nowhere(),
            state: nowhere(),
            scratch: nowhere(),
            account: String::new(),
            line: act(),
            unit: core_base::register::Name::new("second"),
        };
        let quote: crate::native_serving::QuoteFn = |_, _, _, _, _| unreachable!();
        let native = crate::native_serving::NativeServing::new(scope, quote);
        let port = HttpPort::new(Network::reaching_nothing()).with_native(Some(native));
        let endpoint = [("url", "http://127.0.0.1:9/infer"), ("transport", "sse")];
        let endpoint = endpoint.map(|(key, text)| (key.to_string(), Value::Text(text.to_string())));
        let endpoint = Endpoint::parse(&Value::Map(endpoint.into())).unwrap();
        let told = port.start_named(&endpoint, act(), &[]).unwrap().drain();
        let why = "the send has no kept intent".to_string();
        assert_eq!(told, [Event::End(End::BeforeBytes { why })]);
        let refused = port.connect(&endpoint, 1, act(), 1_024, &[]).unwrap_err();
        assert_eq!(refused.word, core_gate::words::NOT_AVAILABLE_HERE);
    }

    const HEAD: &[u8] = b"POST /send HTTP/1.1\r\nHost: mail.example\r\nContent-Length: 0\r\n\r\n";

    /// A deadline that ran out before the request's first byte, in the clear or after the handshake of a session, is a
    /// failed send, and the far side reads nothing of it.
    #[test]
    fn a_deadline_that_ran_out_before_the_first_write_of_the_request_is_failed_and_no_byte_of_it_leaves() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let socket = TcpStream::connect(address).unwrap();
        let mut socket = Bounded { socket, until: Instant::now(), wrote: false };
        let end = port(address, false).dispatch(&mut socket, None, "POST", HEAD, b"");
        assert!(matches!(end, Err(Lost::BeforeAnyByte(_))));
        drop(socket);
        let mut heard = Vec::new();
        listener.accept().unwrap().0.read_to_end(&mut heard).unwrap();
        assert!(heard.is_empty());

        let authority = Authority::new();
        let service = Service::start_over_tls(Vec::new(), authority.certificate_for(MAIL));
        let mut port = port(service.address(), false);
        port.network.leads_to.get_mut(MAIL).unwrap().over_tls = true;
        let port = HttpPort::new(Network { more_trusted_roots: vec![authority.root()], ..port.network.clone() });
        let socket = TcpStream::connect(service.address()).unwrap();
        let mut socket = Bounded { socket, until: Instant::now() + Duration::from_secs(10), wrote: false };
        let mut session = port.session(MAIL).unwrap();
        while session.is_handshaking() {
            session.complete_io(&mut socket).unwrap();
        }
        socket.until = Instant::now();
        let end = port.dispatch(&mut socket, Some(&mut session), "POST", HEAD, b"");
        assert!(matches!(end, Err(Lost::BeforeAnyByte(_))));
    }

    /// A far side in memory, which records how many bytes each read asked for.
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

    /// What the port, whose largest answer is `largest` bytes, reads of `written` as the answer to `method`, and how many
    /// bytes each of its reads asked for.
    fn exchanged(method: &str, written: Vec<u8>, largest: usize) -> (Option<(u16, Vec<u8>)>, Vec<usize>) {
        let mut port = port(NOWHERE.parse().unwrap(), false);
        port.network.largest_answer = largest;
        let mut far = Far { answer: written, asked: Vec::new() };
        let answer = port.exchange(&mut far, method, HEAD, b"").ok();
        (answer.map(|answer| (answer.status, answer.body)), far.asked)
    }

    /// No read asks for more bytes than the largest answer still allows, but for the one byte that tells whether an answer
    /// with no length goes on; a chunk that ends beyond the bound is refused at its size line.
    #[test]
    fn no_read_of_an_answer_asks_for_more_bytes_than_the_largest_answer_still_allows() {
        let head = b"HTTP/1.1 200 -\r\n\r\n";
        for (beyond, whole) in [(0, true), (1, false), (5_000, false)] {
            let written = [head.as_slice(), &vec![b'a'; 1_024 - head.len() + beyond]].concat();
            let (answer, asked) = exchanged("POST", written, 1_024);
            assert_eq!(answer.is_some(), whole, "{beyond}");
            let mut allowed = 1_024usize;
            for asked in asked {
                assert!(asked <= allowed.max(1), "{asked} of {allowed}");
                allowed = allowed.saturating_sub(asked);
            }
        }
        for unfinished in [chunked("1\r\na\r\n"), "HTTP/1.1 200 -\r\nX-Made-Up: one".into(), chunked("fffff\r\n")] {
            let written = [unfinished.as_bytes(), &[b'x'; 5_000]].concat();
            assert_eq!(exchanged("POST", written, unfinished.len()), (None, vec![unfinished.len()]));
        }
    }

    /// With no largest answer (`usize::MAX`, as the program hands it in when its Owner names none) an answer past a
    /// mebibyte comes back whole, however its end is told: by its length, by its last chunk or by the close.
    #[test]
    fn with_no_largest_answer_an_answer_past_a_mebibyte_comes_back_whole_however_its_end_is_told() {
        let body = "herons by the weir ".repeat(1 << 16);
        let sized = format!(
            "HTTP/1.1 200 -\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let in_chunks = chunked(&format!("{:x}\r\n{body}\r\n0\r\n\r\n", body.len()));
        for written in [sized, in_chunks, format!("HTTP/1.1 200 -\r\n\r\n{body}")] {
            let (answer, _) = exchanged("POST", written.into_bytes(), usize::MAX);
            let (status, read) = answer.unwrap();
            assert!(
                status == 200 && read == body.as_bytes(),
                "{} of {} bytes",
                read.len(),
                body.len()
            );
        }
    }

    // Guards against a far side's cookie or challenge reaching the act's answer.
    #[test]
    fn only_named_headers_from_a_far_sides_answer_are_handed_on() {
        let written = b"HTTP/1.1 200 -\r\nContent-Type: text/plain\r\nSet-Cookie: session=chosen\r\nWWW-Authenticate: Bearer realm=\"mail\"\r\nRetry-After: 30\r\nContent-Length: 5\r\n\r\nhello".to_vec();
        let port = port(NOWHERE.parse().unwrap(), false);
        let mut far = Far { answer: written, asked: Vec::new() };
        let answer = port.exchange(&mut far, "POST", HEAD, b"").ok().expect("a whole answer");
        assert_eq!(answer.headers, vec![("Content-Type".to_string(), "text/plain".to_string()), ("Retry-After".to_string(), "30".to_string())]);
    }

    fn chunked(coded: &str) -> String {
        format!("HTTP/1.1 200 -\r\nTransfer-Encoding: chunked\r\n\r\n{coded}")
    }

    fn read_as_the_answer_to(method: &str, written: impl AsRef<[u8]>) -> Option<(u16, Vec<u8>)> {
        exchanged(method, written.as_ref().to_vec(), 1_024).0
    }

    /// An answer is a line of HTTP/1.0 or 1.1 with a status of 100 to 599, and fields; its end is its length, its chunks or
    /// the close, and it has no body to HEAD and at 204 and 304. An interim answer is passed over.
    #[test]
    fn a_head_that_starts_with_no_http_version_and_status_of_three_digits_is_no_answer() {
        let queued = |status| Some((status, b"queued".to_vec()));
        let empty = |status| Some((status, Vec::new()));
        let sized = "HTTP/1.1 200 -\r\nContent-Length: 6\r\n\r\n";
        for (method, written, read) in [
            ("GET", format!("{sized}queued"), queued(200)),
            ("GET", "HTTP/1.0 599\r\nContent-Length:\t 6 \t\r\ncontent-length: 06\r\nX-Made-Up:\r\n\r\nqueued".into(), queued(599)),
            ("GET", sized.into(), None),
            ("HEAD", sized.into(), empty(200)),
            ("HEAD", "HTTP/1.1 200 -\r\nTransfer-Encoding: chunked\r\nContent-Encoding: gzip\r\n\r\n".into(), empty(200)),
            ("GET", "HTTP/1.1 204 -\r\nContent-Length: 6\r\n\r\n".into(), empty(204)),
            ("GET", "HTTP/1.1 304 -\r\nContent-Length: 6\r\n\r\n".into(), empty(304)),
            ("GET", format!("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early\r\nLink: </a>\r\n\r\n{sized}queued"), queued(200)),
            ("GET", "HTTP/1.1 100 Continue\r\n\r\n".into(), None),
            ("GET", "HTTP/1.1 200 -\r\nContent-Length: 3\r\nContent-Length: 6\r\n\r\nqueued".into(), None),
            ("GET", "HTTP/1.1 200 -\r\nContent-Encoding: gzip\r\nContent-Length: 6\r\n\r\nqueued".into(), None),
            ("GET", "HTTP/1.1 200 -\r\nContent-Length: +6\r\n\r\nqueued".into(), None),
        ] {
            assert_eq!(read_as_the_answer_to(method, &written), read, "{method} {written:?}");
        }
        // A value may hold any byte above the controls.
        let no_text = [b"HTTP/1.1 200 \xfc\r\nX-Made-Up: \xff\xfe\r\nContent-Length: 6\r\n\r\nqueued".as_slice()].concat();
        assert_eq!(read_as_the_answer_to("GET", no_text), queued(200));
        let first_lines = [
            "\u{ff} 200 -", "ICY 200 OK", "http/1.1 200 -", "HTTP/1 200 -", "HTTP/1.1  200 -", "HTTP/1.1 20 -", "HTTP/1.1 2000 -",
            "HTTP/1.1 200-", "HTTP/1.1 2x0 -", "HTTP/1.1", "HTTP/1.1 +200 -", "HTTP/0.9 200 -", "HTTP/1.2 200 -", "HTTP/2 200",
            "HTTP/1.1 099 -", "HTTP/1.1 600 -", "HTTP/1.1 200 a\rb", "HTTP/1.1 200 a\nb", "HTTP/1.1 200 a\u{0}b", "HTTP/1.1 200 a\u{7f}b",
        ];
        let fields = [
            "not-a-field", "Content-Length : 0", " Content-Length: 0", "\u{c}Content-Length: 0", ": one", "X Made Up: one",
            "X-Made-Up: o\u{0}ne", "X-Made-Up: one\r\n folded", "X-Made-Up: one\r\n\tfolded", "Content-Length: \u{c}0",
            "Content-Length: 0\u{b}", "Transfer-Encoding: \rchunked", "Transfer-Encoding: gzip", "Transfer-Encoding: gzip, chunked",
        ];
        let heads = first_lines.map(|line| format!("{line}\r\n")).into_iter().chain(fields.map(|field| format!("HTTP/1.1 200 -\r\n{field}\r\n")));
        for head in heads {
            let written = format!("{head}Content-Length: 0\r\n\r\n");
            assert_eq!(read_as_the_answer_to("GET", &written), None, "{written:?}");
        }
    }

    /// Chunks are joined to one body, past extensions as the grammar writes them and trailers that are fields; whatever part
    /// of a body has come is "not yet" until its last byte, and a malformed one is no answer, for its own reason.
    #[test]
    fn a_chunked_answer_is_read_whole_and_a_malformed_one_or_another_coding_is_no_answer() {
        let whole = |body: &str| Ok(Some(body.as_bytes().to_vec()));
        let in_parts = "3\r\nque\r\nb;made-up=1\r\nued as 7 on\r\nA\r\n a Tuesday\r\n0\r\nX-Made-Up: one\r\nX-Second: \ttwo\r\n\r\n";
        assert_eq!(unchunked(in_parts.as_bytes(), 1_000), whole("queued as 7 on a Tuesday"));
        for come in 0..in_parts.len() {
            assert_eq!(unchunked(&in_parts.as_bytes()[..come], 1_000), Ok(None), "{come}");
        }
        for beside in ["Content-Length: 2", "Content-Length: nope"] {
            let written = format!("HTTP/1.1 200 -\r\n{beside}\r\ntransfer-encoding: Chunked\r\n\r\n6\r\nqueued\r\n0\r\n\r\n");
            assert_eq!(read_as_the_answer_to("POST", written), Some((200, b"queued".to_vec())));
        }
        for size in ["6 \t", "6;made-up", "6 ;\tmade-up = one;second", "6;made-up=\"a;b \\\" c\" ; second=2 ", "6;a=\"\";b"] {
            assert_eq!(unchunked(format!("{size}\r\nqueued\r\n0;a \t\r\n\r\n").as_bytes(), 1_000), whole("queued"), "{size:?}");
        }
        let extensions = ["6;", "6;;a", "6;=1", "6;made up", "6;made-up=", "6;made-up=\"open", "6;made-up=\"a\"b", "6;made-up=\"a\\", "6 made-up", "6;made-up=\u{1}", "6;\"quoted\"", "6;made-up=\"\u{7f}\"", "6,6", "6;a\rb"];
        let sizes = ["six", "+6", " 6", "\t6", ""];
        let bad = extensions.map(|size| (size, NO_CHUNK_EXTENSION)).into_iter().chain(sizes.map(|size| (size, NO_HEX_SIZE)));
        let bad = bad.chain([("3", CHUNK_LIES), ("7", CHUNK_LIES), ("fffff", CHUNK_BEYOND_THE_BOUND)]);
        for (size, why) in bad {
            let coded = format!("{size}\r\nqueued\r\n0\r\n\r\n");
            assert_eq!(unchunked(coded.as_bytes(), 1_000), Err(why), "{size:?}");
            assert_eq!(read_as_the_answer_to("POST", chunked(&coded)), None, "{size:?}");
        }
        for trailer in ["not-a-field", ": one", "X Made Up: one", "X-Made-Up: o\u{0}ne"] {
            let coded = format!("6\r\nqueued\r\n0\r\n{trailer}\r\n\r\n");
            assert_eq!(unchunked(coded.as_bytes(), 1_000), Err(TRAILER_IS_NO_FIELD), "{trailer:?}");
        }
    }

    /// The fixed resolver gives the addresses handed in for a name, in their order; this machine's reads an address as it is.
    #[test]
    fn the_fixed_resolver_knows_the_names_handed_in_and_this_machines_reads_an_address_as_it_is() {
        let addresses: Vec<IpAddr> = vec!["127.0.0.2".parse().unwrap(), "127.0.0.1".parse().unwrap()];
        let fixed = Resolver::Fixed([(MAIL.to_string(), addresses.clone())].into());
        let at = |ip: &IpAddr| SocketAddr::new(*ip, 443);
        assert_eq!(fixed.addresses(MAIL, 443), [at(&addresses[0]), at(&addresses[1])]);
        assert!(fixed.addresses("other.example", 443).is_empty());
        assert_eq!(Resolver::OfThisMachine.addresses("127.0.0.1", 443), [at(&addresses[1])]);
    }
}
