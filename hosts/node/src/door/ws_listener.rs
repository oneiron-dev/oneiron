//! The host's live WebSocket door listener, bound by default and live-rebound from the
//! machine-scoped Setting `machine.ws_listen`.
//!
//! Starts immediately with nothing named and nothing set (defaulting to loopback `127.0.0.1:0`),
//! publishes the bound address beside the Owner's door (`<keys>/ws-door`) and in `status`, and
//! reconciles live whenever `machine.ws_listen` changes — with no host restart. Every connection
//! is admitted only through [`ws::upgrade::accept`] and [`ws::upgrade::bind_connection_key`]
//! (`Gate::bind_key`), with no Origin allowlist and no loopback-only rule, then exchanges `hello`
//! and serves typed RPC concurrently through [`ws_rpc::Route::serve`].

use super::ws_invitee::AdmittedInvitee;
use super::ws_machine::AdmittedMachineJoin;
use super::{Asked, Reply, What, bind, ws_rpc};
use crate::outside::Given;
use crate::ws::upgrade::{AuthDenied, UpgradeRequest};
use crate::ws::{self, Limits, Socket};
use core_base::register::{Name, Refusal};
use core_gate::call::BoundKey;
use core_gate::types::CallId;
use core_machine::MachineId;
use core_people::{Challenge, Presented};
use core_secret::{PublicKey, PurposeSigner};
use host_door_client::ws::{
    ChannelBinding, PEER_PROOF_HEADER, PeerLinkProof, SEALED_GREETING_VERSION, SealedGreeting,
    TLS_RECORD_HANDSHAKE, WS_DOOR_CANNOT_PROVE, WS_PEER_SEAL_REQUIRED,
    WS_PLAIN_BEYOND_LOOPBACK_REFUSED, WireRefusalLine, door_proof_message, tls13_ring_provider,
};
use host_door_client::{
    Caller, INVITE_PROOF_HEADER, InviteeProof, MACHINE_JOIN_PROOF_HEADER, MachineJoinProof,
    fresh_bytes, ws_door_in,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage};
use rustls::sign::CertifiedKey;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tungstenite::http::StatusCode;

/// Header carrying the caller's hex-encoded JSON [`Caller`] proof over the upgrade challenge.
const PROOF_HEADER: &str = "X-Oneiron-Proof";

/// Bound for completing challenge + HTTP upgrade + `hello` on one incoming connection.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Brief initial peek before writing the pre-HTTP challenge line on plain-allowed listeners: a
/// TLS 1.3 client (`0x16`) or raw HTTP client speaking immediately wakes `poll_readable` at once.
const CLIENT_FIRST_WAIT: Duration = Duration::from_millis(100);

/// Initial wait for TLS `ClientHello` on a non-loopback listener while
/// `machine.ws_plain_beyond_loopback` is false. TLS clients wake immediately on the first `0x16`
/// byte with zero added wait; silent plain clients are refused cleanly after this window.
const SEALED_ONLY_CLIENT_FIRST_WAIT: Duration = Duration::from_millis(1_000);

const PLAIN_BEYOND_LOOPBACK_WHY: &str = "plain outside-door connections beyond loopback are \
    refused by default: connect over TLS 1.3 or enable machine.ws_plain_beyond_loopback";

const CANNOT_PROVE_WHY: &str =
    "the outside door holds no signing key for this machine and cannot prove its identity";

/// Counter for unique temporary file names when atomically publishing `<keys>/ws-door`.
static ADDR_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// One sealed outside-door connection proved by a machine of this vault (or the pairing issuer
/// while joining). Private fields ensure it can only be constructed by [`bind_peer_connection`].
pub(super) struct AdmittedPeer {
    peer: MachineId,
    key: PublicKey,
}

impl AdmittedPeer {
    pub(super) fn peer(&self) -> MachineId {
        self.peer
    }

    pub(super) fn key(&self) -> PublicKey {
        self.key
    }
}

/// Verifies one channel-bound peer-machine upgrade handshake on the door's main loop, spending the
/// issued challenge once and admitting only a machine held as in by this vault (or the answered
/// pairing link's issuer before join).
pub(super) fn bind_peer_connection(
    host: &mut crate::Host,
    call: CallId,
    binding: &ChannelBinding,
    salt: &[u8; 32],
    proof: &PeerLinkProof,
) -> Result<AdmittedPeer, Refusal> {
    let Some(asked) = host.asked.remove(&call) else {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the upgrade challenge was not issued by this host or was already spent",
        ));
    };
    if host.given.is_none() {
        return Err(Refusal::new(
            core_replica::words::PEER_UNREACHABLE,
            "this host hears no other machine at its door",
        ));
    }
    let challenge = host.gate.challenge_for(call, asked);
    let proved = proof
        .verify(
            binding,
            salt,
            challenge.vault,
            MachineId(challenge.machine),
            challenge.at,
        )
        .map_err(|r| Refusal::new(core_people::words::BAD_PROOF, r.why().to_owned()))?;
    host.gate
        .verify_peer_membership(proved.machine(), &proved.key())?;
    Ok(AdmittedPeer {
        peer: proved.machine(),
        key: proved.key(),
    })
}

/// Authentication requests from WebSocket connection threads into the door's main loop.
pub(super) enum WsAuth {
    Challenge {
        call: CallId,
        reply: mpsc::Sender<Challenge>,
    },
    Bind {
        call: CallId,
        presented: Presented,
        reply: mpsc::Sender<Result<BoundKey, Refusal>>,
    },
    BindInvitee {
        call: CallId,
        proof: InviteeProof,
        channel_binding: Option<[u8; 32]>,
        reply: mpsc::Sender<Result<AdmittedInvitee, Refusal>>,
    },
    BindPeer {
        call: CallId,
        binding: ChannelBinding,
        salt: [u8; 32],
        proof: PeerLinkProof,
        reply: mpsc::Sender<Result<AdmittedPeer, Refusal>>,
    },
    CheckPeer {
        peer: MachineId,
        key: PublicKey,
        reply: mpsc::Sender<Result<(), String>>,
    },
    BindMachineJoin {
        call: CallId,
        proof: MachineJoinProof,
        channel_binding: Option<[u8; 32]>,
        reply: mpsc::Sender<Result<AdmittedMachineJoin, Refusal>>,
    },
    DropChallenge {
        call: CallId,
    },
}

/// Handle used by connection threads to ask the door loop for challenges and key bindings.
#[derive(Clone)]
struct WsAuthClient {
    send: mpsc::Sender<Asked>,
    waiting: Arc<AtomicBool>,
}

impl WsAuthClient {
    fn submit(&self, auth: WsAuth) -> io::Result<()> {
        let asked = Asked {
            what: What::WsAuth(auth),
            reply: Reply::None,
            came: Instant::now(),
            steps: None,
            items: Vec::new(),
        };
        self.send
            .send(asked)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the door has stopped"))?;
        self.waiting.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn challenge(&self, call: CallId) -> io::Result<Challenge> {
        let (reply, rx) = mpsc::channel();
        self.submit(WsAuth::Challenge { call, reply })?;
        rx.recv()
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the door has stopped"))
    }

    fn bind(&self, call: CallId, presented: Presented) -> Result<BoundKey, AuthDenied> {
        let (reply, rx) = mpsc::channel();
        self.submit(WsAuth::Bind {
            call,
            presented,
            reply,
        })
        .map_err(|_| AuthDenied::new("the door has stopped"))?;
        match rx.recv() {
            Ok(Ok(bound)) => Ok(bound),
            Ok(Err(refusal)) => Err(AuthDenied::from(refusal)),
            Err(_) => Err(AuthDenied::new("the door has stopped")),
        }
    }

    fn bind_invitee(
        &self,
        call: CallId,
        proof: InviteeProof,
        channel_binding: Option<[u8; 32]>,
    ) -> Result<AdmittedInvitee, AuthDenied> {
        let (reply, rx) = mpsc::channel();
        self.submit(WsAuth::BindInvitee {
            call,
            proof,
            channel_binding,
            reply,
        })
        .map_err(|_| AuthDenied::new("the door has stopped"))?;
        match rx.recv() {
            Ok(Ok(admitted)) => Ok(admitted),
            Ok(Err(refusal)) => Err(AuthDenied::with_refusal_word(refusal)),
            Err(_) => Err(AuthDenied::new("the door has stopped")),
        }
    }

    fn bind_peer(
        &self,
        call: CallId,
        binding: ChannelBinding,
        salt: [u8; 32],
        proof: PeerLinkProof,
    ) -> Result<AdmittedPeer, AuthDenied> {
        let (reply, rx) = mpsc::channel();
        self.submit(WsAuth::BindPeer {
            call,
            binding,
            salt,
            proof,
            reply,
        })
        .map_err(|_| AuthDenied::new("the door has stopped"))?;
        match rx.recv() {
            Ok(Ok(admitted)) => Ok(admitted),
            Ok(Err(refusal)) => Err(AuthDenied::with_refusal_word(refusal)),
            Err(_) => Err(AuthDenied::new("the door has stopped")),
        }
    }

    fn bind_machine_join(
        &self,
        call: CallId,
        proof: MachineJoinProof,
        channel_binding: Option<[u8; 32]>,
    ) -> Result<AdmittedMachineJoin, AuthDenied> {
        let (reply, rx) = mpsc::channel();
        self.submit(WsAuth::BindMachineJoin {
            call,
            proof,
            channel_binding,
            reply,
        })
        .map_err(|_| AuthDenied::new("the door has stopped"))?;
        match rx.recv() {
            Ok(Ok(admitted)) => Ok(admitted),
            Ok(Err(refusal)) => Err(AuthDenied::with_refusal_word(refusal)),
            Err(_) => Err(AuthDenied::new("the door has stopped")),
        }
    }

    fn drop_challenge(&self, call: CallId) {
        let _ = self.submit(WsAuth::DropChallenge { call });
    }
}

/// Ensures an issued challenge that never reached [`WsAuthClient::bind`] is cleaned from
/// `host.asked`.
struct ChallengeGuard<'a> {
    auth: &'a WsAuthClient,
    call: CallId,
    armed: bool,
}

impl<'a> ChallengeGuard<'a> {
    fn new(auth: &'a WsAuthClient, call: CallId) -> Self {
        Self {
            auth,
            call,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ChallengeGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.auth.drop_challenge(self.call);
        }
    }
}

enum WsTarget {
    Tcp(String),
    Unix(PathBuf),
}

fn parse_target(raw: &str) -> WsTarget {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return WsTarget::Tcp(core_machine::DEFAULT_WS_LISTEN.to_owned());
    }
    if let Some(path) = trimmed.strip_prefix("unix:") {
        return WsTarget::Unix(PathBuf::from(path));
    }
    if trimmed.starts_with('/') {
        return WsTarget::Unix(PathBuf::from(trimmed));
    }
    WsTarget::Tcp(trimmed.to_owned())
}

enum RawListener {
    Tcp {
        listener: TcpListener,
        local_addr: SocketAddr,
    },
    Unix {
        listener: UnixListener,
        path: PathBuf,
    },
}

impl RawListener {
    fn bind_target(target: WsTarget) -> io::Result<(Self, String)> {
        match target {
            WsTarget::Tcp(addr) => {
                let listener = TcpListener::bind(&addr)?;
                let local_addr = listener.local_addr()?;
                let bound = local_addr.to_string();
                listener.set_nonblocking(true)?;
                Ok((
                    Self::Tcp {
                        listener,
                        local_addr,
                    },
                    bound,
                ))
            }
            WsTarget::Unix(path) => {
                if path.as_os_str().is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "empty Unix socket path for machine.ws_listen",
                    ));
                }
                let listener = bind(&path)?;
                listener.set_nonblocking(true)?;
                let bound = path.to_string_lossy().into_owned();
                Ok((Self::Unix { listener, path }, bound))
            }
        }
    }

    fn fd(&self) -> RawFd {
        match self {
            Self::Tcp { listener, .. } => listener.as_raw_fd(),
            Self::Unix { listener, .. } => listener.as_raw_fd(),
        }
    }
}

/// Builds an ephemeral in-memory TLS 1.3 RFC 7250 Raw Public Key server config (X25519 key
/// agreement, TLS 1.3 AEAD suites, resumption and session tickets disabled).
pub(crate) fn build_tls_server_config() -> io::Result<Arc<ServerConfig>> {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| io::Error::other("failed to generate ephemeral outside-door TLS key"))?;
    let provider = tls13_ring_provider();
    let signing_key = provider
        .key_provider
        .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            pkcs8.as_ref().to_vec(),
        )))
        .map_err(|e| {
            io::Error::other(format!(
                "failed to load ephemeral outside-door TLS key: {e}"
            ))
        })?;
    let spki = signing_key
        .public_key()
        .ok_or_else(|| io::Error::other("ephemeral Ed25519 TLS key returned no SPKI"))?;
    let certified = CertifiedKey::new(
        vec![CertificateDer::from(spki.as_ref().to_vec())],
        signing_key,
    );
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| io::Error::other(format!("TLS 1.3 server config failed: {e}")))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(Arc::new(
            certified,
        ))));
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.max_early_data_size = 0;
    config.send_tls13_tickets = 0;
    Ok(Arc::new(config))
}

enum ShutdownHandle {
    Tcp(TcpStream),
    Unix(UnixStream),
}

impl ShutdownHandle {
    fn shutdown(&self) {
        match self {
            Self::Tcp(stream) => {
                let _ = stream.shutdown(Shutdown::Both);
            }
            Self::Unix(stream) => {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }
}

/// Tracks active WebSocket streams so host shutdown wakes and closes idle connections cleanly.
#[derive(Default)]
struct ActiveConns {
    next: AtomicU64,
    open: Mutex<BTreeMap<u64, ShutdownHandle>>,
}

impl ActiveConns {
    fn register(self: &Arc<Self>, handle: ShutdownHandle) -> ConnGuard {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, handle);
        ConnGuard {
            active: Arc::clone(self),
            id,
        }
    }

    fn shutdown_all(&self) {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        for handle in open.values() {
            handle.shutdown();
        }
    }
}

struct ConnGuard {
    active: Arc<ActiveConns>,
    id: u64,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.active
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
    }
}

struct RunningAcceptor {
    stop: Arc<AtomicBool>,
    waker: UnixStream,
    thread: Option<JoinHandle<()>>,
}

impl RunningAcceptor {
    fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = (&self.waker).write(&[1]);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Manages the host's live WebSocket listener, address publication, and graceful shutdown.
pub(super) struct Manager {
    addr_file: Option<PathBuf>,
    route: ws_rpc::Route,
    auth: WsAuthClient,
    given: Option<Given>,
    tls_config: Arc<ServerConfig>,
    door_signer: Arc<Mutex<Option<Arc<PurposeSigner>>>>,
    plain_beyond_loopback: Arc<AtomicBool>,
    configured: Option<String>,
    bound: Option<String>,
    acceptor: Option<RunningAcceptor>,
    active: Arc<ActiveConns>,
}

impl Manager {
    pub(super) fn new(
        owner_door: &Path,
        route: ws_rpc::Route,
        send: mpsc::Sender<Asked>,
        waiting: Arc<AtomicBool>,
        given: Option<Given>,
    ) -> io::Result<Self> {
        let tls_config = build_tls_server_config()?;
        Ok(Self {
            addr_file: owner_door.parent().map(ws_door_in),
            route,
            auth: WsAuthClient { send, waiting },
            given,
            tls_config,
            door_signer: Arc::new(Mutex::new(None)),
            plain_beyond_loopback: Arc::new(AtomicBool::new(false)),
            configured: None,
            bound: None,
            acceptor: None,
            active: Arc::new(ActiveConns::default()),
        })
    }

    pub(super) fn initialized(&self) -> bool {
        self.configured.is_some()
    }

    pub(super) fn bound(&self) -> Option<&str> {
        self.bound.as_deref()
    }

    /// Reconciles the live listener against `configured` (`machine.ws_listen`),
    /// `plain_beyond_loopback` (`machine.ws_plain_beyond_loopback`), and this machine's door
    /// signing key. Policy and signer changes take effect immediately with no rebind.
    pub(super) fn reconcile(
        &mut self,
        configured: &str,
        plain_beyond_loopback: bool,
        door_signer: Option<PurposeSigner>,
    ) {
        self.plain_beyond_loopback
            .store(plain_beyond_loopback, Ordering::SeqCst);
        *self
            .door_signer
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = door_signer.map(Arc::new);

        let trimmed = configured.trim();
        let desired = if trimmed.is_empty() {
            core_machine::DEFAULT_WS_LISTEN
        } else {
            trimmed
        };
        if self.configured.as_deref() == Some(desired) {
            return;
        }
        self.stop_acceptor();
        self.configured = Some(desired.to_owned());
        match RawListener::bind_target(parse_target(desired)) {
            Ok((listener, bound)) => match self.spawn_acceptor(listener) {
                Ok(acceptor) => {
                    self.acceptor = Some(acceptor);
                    self.bound = Some(bound.clone());
                    self.write_addr_file(&bound);
                }
                Err(err) => {
                    eprintln!(
                        "host.ws: failed to start WebSocket door acceptor at {desired}: {err}"
                    );
                    self.bound = None;
                    self.remove_addr_file();
                }
            },
            Err(err) => {
                eprintln!("host.ws: failed to bind WebSocket door at {desired}: {err}");
                self.bound = None;
                self.remove_addr_file();
            }
        }
    }

    /// Stops accepting new WebSocket connections and removes the published address file.
    pub(super) fn stop_accepting(&mut self) {
        self.stop_acceptor();
        self.bound = None;
        self.remove_addr_file();
    }

    /// Stops accepting and closes all active WebSocket connections.
    pub(super) fn shutdown(&mut self) {
        self.stop_accepting();
        self.active.shutdown_all();
    }

    fn stop_acceptor(&mut self) {
        if let Some(acceptor) = self.acceptor.take() {
            acceptor.stop();
        }
    }

    fn spawn_acceptor(&self, listener: RawListener) -> io::Result<RunningAcceptor> {
        let (wake, waker) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        waker.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let auth = self.auth.clone();
        let route = self.route.clone();
        let given = self.given.clone();
        let active = Arc::clone(&self.active);
        let tls_config = Arc::clone(&self.tls_config);
        let door_signer = Arc::clone(&self.door_signer);
        let plain_beyond_loopback = Arc::clone(&self.plain_beyond_loopback);
        let thread = thread::spawn(move || {
            accept_loop(
                listener,
                wake,
                stop_thread,
                auth,
                route,
                given,
                active,
                tls_config,
                door_signer,
                plain_beyond_loopback,
            );
        });
        Ok(RunningAcceptor {
            stop,
            waker,
            thread: Some(thread),
        })
    }

    fn write_addr_file(&self, bound: &str) {
        let Some(path) = &self.addr_file else {
            return;
        };
        let Some(parent) = path.parent() else {
            return;
        };
        let seq = ADDR_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".ws-door.tmp.{}.{seq}", std::process::id()));
        let write = (|| -> io::Result<()> {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            writeln!(file, "{bound}")?;
            file.flush()?;
            std::fs::rename(&tmp, path)?;
            Ok(())
        })();
        if let Err(err) = write {
            let _ = std::fs::remove_file(&tmp);
            eprintln!("host.ws: failed to write {}: {err}", path.display());
        }
    }

    fn remove_addr_file(&self) {
        if let Some(path) = &self.addr_file
            && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
fn accept_loop(
    listener: RawListener,
    mut wake: UnixStream,
    stop: Arc<AtomicBool>,
    auth: WsAuthClient,
    route: ws_rpc::Route,
    given: Option<Given>,
    active: Arc<ActiveConns>,
    tls_config: Arc<ServerConfig>,
    door_signer: Arc<Mutex<Option<Arc<PurposeSigner>>>>,
    plain_beyond_loopback: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::SeqCst) {
        if poll_accept_or_wake(listener.fd(), wake.as_raw_fd()).is_err() {
            break;
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        // Drain any wakeup bytes without blocking.
        let _ = wake.read(&mut [0u8; 64]);
        match &listener {
            RawListener::Tcp {
                listener: tcp,
                local_addr,
            } => {
                let local_addr = *local_addr;
                loop {
                    match tcp.accept() {
                        Ok((stream, peer)) => {
                            if stream.set_nonblocking(false).is_err() {
                                continue;
                            }
                            let (auth, route, given, active) = (
                                auth.clone(),
                                route.clone(),
                                given.clone(),
                                Arc::clone(&active),
                            );
                            let (tls_config, door_signer, plain_beyond_loopback) = (
                                Arc::clone(&tls_config),
                                Arc::clone(&door_signer),
                                Arc::clone(&plain_beyond_loopback),
                            );
                            thread::spawn(move || {
                                handle_tcp_connection(
                                    stream,
                                    local_addr,
                                    peer,
                                    tls_config,
                                    door_signer,
                                    plain_beyond_loopback,
                                    auth,
                                    route,
                                    given,
                                    active,
                                );
                            });
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            }
            RawListener::Unix { listener: unix, .. } => loop {
                match unix.accept() {
                    Ok((stream, _)) => {
                        if stream.set_nonblocking(false).is_err() {
                            continue;
                        }
                        let peer = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
                        let (auth, route, active) =
                            (auth.clone(), route.clone(), Arc::clone(&active));
                        thread::spawn(move || {
                            handle_unix_connection(stream, peer, auth, route, active);
                        });
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            },
        }
    }
    if let RawListener::Unix {
        listener: unix,
        path,
    } = listener
    {
        drop(unix);
        if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_socket()) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

struct ServerTlsStream(StreamOwned<ServerConnection, TcpStream>);

impl ServerTlsStream {
    fn into_parts(self) -> (ServerConnection, TcpStream) {
        self.0.into_parts()
    }
}

impl Read for ServerTlsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for ServerTlsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl AsRawFd for ServerTlsStream {
    fn as_raw_fd(&self) -> RawFd {
        self.0.get_ref().as_raw_fd()
    }
}

impl Socket for ServerTlsStream {
    fn nonblocking(&self, on: bool) -> io::Result<()> {
        self.0.get_ref().set_nonblocking(on)
    }
}

trait WsStream: Socket + Send + 'static {
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()>;
    fn shutdown_handle(&self) -> io::Result<ShutdownHandle>;
    fn serve_peer_link(
        _wire: crate::ws::Wire<Self>,
        _peer: MachineId,
        _key: PublicKey,
        _given: &Given,
    ) where
        Self: Sized,
    {
    }
}

impl WsStream for TcpStream {
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)?;
        self.set_write_timeout(timeout)
    }

    fn shutdown_handle(&self) -> io::Result<ShutdownHandle> {
        self.try_clone().map(ShutdownHandle::Tcp)
    }
}

impl WsStream for ServerTlsStream {
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.get_ref().set_read_timeout(timeout)?;
        self.0.get_ref().set_write_timeout(timeout)
    }

    fn shutdown_handle(&self) -> io::Result<ShutdownHandle> {
        self.0.get_ref().try_clone().map(ShutdownHandle::Tcp)
    }

    fn serve_peer_link(
        wire: crate::ws::Wire<Self>,
        peer: MachineId,
        key: PublicKey,
        given: &Given,
    ) {
        let (stream, buffered, config) = wire.into_peer_parts();
        let (conn, tcp) = stream.into_parts();
        let ws = tungstenite::protocol::WebSocketContext::from_partially_read(
            buffered,
            tungstenite::protocol::Role::Server,
            Some(config),
        );
        given.serve_accepted_peer(
            peer,
            key,
            crate::outside::door_path::link::PeerLink::new(
                ws,
                rustls::Connection::Server(conn),
                None,
                tcp,
            ),
        );
    }
}

impl WsStream for UnixStream {
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)?;
        self.set_write_timeout(timeout)
    }

    fn shutdown_handle(&self) -> io::Result<ShutdownHandle> {
        self.try_clone().map(ShutdownHandle::Unix)
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_tcp_connection(
    mut stream: TcpStream,
    local_addr: SocketAddr,
    peer: SocketAddr,
    tls_config: Arc<ServerConfig>,
    door_signer: Arc<Mutex<Option<Arc<PurposeSigner>>>>,
    plain_beyond_loopback: Arc<AtomicBool>,
    auth: WsAuthClient,
    route: ws_rpc::Route,
    given: Option<Given>,
    active: Arc<ActiveConns>,
) {
    let Ok(handle) = stream.shutdown_handle() else {
        return;
    };
    let _conn_guard = active.register(handle);
    let _ = stream.set_nodelay(true);
    if stream.set_timeouts(Some(HANDSHAKE_TIMEOUT)).is_err() {
        return;
    }

    let on_loopback = local_addr.ip().is_loopback() && peer.ip().is_loopback();
    let allow_plain = on_loopback || plain_beyond_loopback.load(Ordering::SeqCst);
    let wait = if allow_plain {
        CLIENT_FIRST_WAIT
    } else {
        SEALED_ONLY_CLIENT_FIRST_WAIT
    };

    match poll_readable(stream.as_raw_fd(), wait) {
        Ok(true) => {
            let mut first = [0u8; 1];
            match stream.peek(&mut first) {
                Ok(1) if first[0] == TLS_RECORD_HANDSHAKE => {
                    handle_sealed_connection(
                        stream,
                        peer,
                        tls_config,
                        door_signer,
                        auth,
                        route,
                        given,
                    );
                    return;
                }
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    if !allow_plain {
                        write_http_plain_refused(&mut stream);
                        return;
                    }
                    let _ = ws::upgrade::accept(stream, peer, Limits::default(), |_req| {
                        Err::<BoundKey, _>(AuthDenied::new(
                            "unverified upgrade: missing challenge proof",
                        ))
                    });
                    return;
                }
            }
        }
        Err(_) => return,
        Ok(false) => {
            if !allow_plain {
                write_line_plain_refused(&mut stream);
                return;
            }
        }
    }

    serve_plain_challenge_and_upgrade(stream, peer, auth, route);
}

fn handle_unix_connection(
    stream: UnixStream,
    peer: SocketAddr,
    auth: WsAuthClient,
    route: ws_rpc::Route,
    active: Arc<ActiveConns>,
) {
    let Ok(handle) = stream.shutdown_handle() else {
        return;
    };
    let _conn_guard = active.register(handle);
    if stream.set_timeouts(Some(HANDSHAKE_TIMEOUT)).is_err() {
        return;
    }

    // If the peer immediately sends HTTP bytes without waiting for a challenge, never write a
    // challenge prefix in front of the HTTP 401 response; refuse directly before protocol switch.
    match poll_readable(stream.as_raw_fd(), CLIENT_FIRST_WAIT) {
        Ok(true) => {
            let _ = ws::upgrade::accept(stream, peer, Limits::default(), |_req| {
                Err::<BoundKey, _>(AuthDenied::new(
                    "unverified upgrade: missing challenge proof",
                ))
            });
            return;
        }
        Err(_) => return,
        Ok(false) => {}
    }

    serve_plain_challenge_and_upgrade(stream, peer, auth, route);
}

fn write_line_plain_refused(stream: &mut TcpStream) {
    let refusal = WireRefusalLine::new(WS_PLAIN_BEYOND_LOOPBACK_REFUSED, PLAIN_BEYOND_LOOPBACK_WHY);
    if let Ok(line) = serde_json::to_string(&refusal) {
        let _ = writeln!(stream, "{line}");
        let _ = stream.flush();
    }
    let _ = stream.shutdown(Shutdown::Write);
}

fn drain_nonblocking(stream: &mut TcpStream) {
    let _ = stream.set_nonblocking(true);
    let mut buf = [0u8; 4096];
    let mut drained = 0usize;
    while drained < 64 * 1024 {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => drained += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let _ = stream.set_nonblocking(false);
}

fn write_http_plain_refused(stream: &mut TcpStream) {
    drain_nonblocking(stream);
    let body = format!("{WS_PLAIN_BEYOND_LOOPBACK_REFUSED}: {PLAIN_BEYOND_LOOPBACK_WHY}\n");
    let _ = ws::upgrade::write_http_refusal(
        &mut *stream,
        StatusCode::FORBIDDEN,
        Some(WS_PLAIN_BEYOND_LOOPBACK_REFUSED),
        Some(&body),
    );
    let _ = stream.shutdown(Shutdown::Write);
}

fn write_sealed_cannot_prove(tls: &mut ServerTlsStream) {
    let refusal = WireRefusalLine::new(WS_DOOR_CANNOT_PROVE, CANNOT_PROVE_WHY);
    if let Ok(line) = serde_json::to_string(&refusal) {
        let _ = writeln!(tls, "{line}");
        let _ = tls.flush();
    }
    tls.0.conn.send_close_notify();
    let _ = tls.flush();
    let _ = tls.0.get_mut().shutdown(Shutdown::Write);
}

fn handle_sealed_connection(
    mut stream: TcpStream,
    peer: SocketAddr,
    tls_config: Arc<ServerConfig>,
    door_signer: Arc<Mutex<Option<Arc<PurposeSigner>>>>,
    auth: WsAuthClient,
    route: ws_rpc::Route,
    given: Option<Given>,
) {
    let Ok(mut conn) = ServerConnection::new(tls_config) else {
        return;
    };
    while conn.is_handshaking() {
        match conn.complete_io(&mut stream) {
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        }
    }
    let Ok(binding) = ChannelBinding::from_server(&conn) else {
        return;
    };
    let mut tls = ServerTlsStream(StreamOwned::new(conn, stream));

    let signer = door_signer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let Some(signer) = signer else {
        write_sealed_cannot_prove(&mut tls);
        return;
    };

    let salt = fresh_bytes();
    let call = CallId(binding.upgrade_call_id(&salt));
    let Ok(challenge) = auth.challenge(call) else {
        return;
    };
    let mut challenge_guard = ChallengeGuard::new(&auth, call);
    let door_key = signer.public();
    if MachineId::of_key(&door_key).0 != challenge.machine {
        write_sealed_cannot_prove(&mut tls);
        return;
    }
    let proof_msg = door_proof_message(
        SEALED_GREETING_VERSION,
        &binding,
        &salt,
        challenge.vault,
        challenge.machine,
        challenge.at,
    );
    let door_signature = signer.sign(&proof_msg);
    let greeting = SealedGreeting {
        version: SEALED_GREETING_VERSION,
        vault: challenge.vault,
        machine: challenge.machine,
        at: challenge.at,
        salt,
        door_key,
        door_signature,
    };
    let Ok(greeting_line) = serde_json::to_string(&greeting) else {
        return;
    };
    if writeln!(tls, "{greeting_line}").is_err() || tls.flush().is_err() {
        return;
    }

    finish_upgrade_and_serve(
        tls,
        peer,
        call,
        ChannelProofKind::Sealed(&binding, salt),
        &mut challenge_guard,
        &auth,
        &route,
        given.as_ref(),
    );
}

fn serve_plain_challenge_and_upgrade<S: WsStream>(
    mut stream: S,
    peer: SocketAddr,
    auth: WsAuthClient,
    route: ws_rpc::Route,
) {
    let call = CallId::of(&[b"ws.upgrade", &fresh_bytes()]);
    let Ok(challenge) = auth.challenge(call) else {
        return;
    };
    let mut challenge_guard = ChallengeGuard::new(&auth, call);
    let Ok(challenge_line) = serde_json::to_string(&challenge) else {
        return;
    };
    if writeln!(stream, "{challenge_line}").is_err() || stream.flush().is_err() {
        return;
    }

    finish_upgrade_and_serve(
        stream,
        peer,
        call,
        ChannelProofKind::Plain,
        &mut challenge_guard,
        &auth,
        &route,
        None,
    );
}

#[derive(Clone, Copy)]
enum ChannelProofKind<'a> {
    Plain,
    Sealed(&'a ChannelBinding, [u8; 32]),
}

#[allow(clippy::too_many_arguments)]
fn finish_upgrade_and_serve<S: WsStream>(
    stream: S,
    peer: SocketAddr,
    call: CallId,
    channel: ChannelProofKind<'_>,
    challenge_guard: &mut ChallengeGuard<'_>,
    auth: &WsAuthClient,
    route: &ws_rpc::Route,
    given: Option<&Given>,
) {
    let admitted = ws::upgrade::accept(stream, peer, Limits::default(), |req| {
        verify_upgrade_request(req, call, channel, challenge_guard, auth)
    });
    let Ok(admitted) = admitted else {
        return;
    };
    let (mut wire, actor) = admitted.into_parts();
    match actor {
        DoorActor::Bound(bound_key) => {
            if wire.handshake_hello().is_err() || wire.stream().set_timeouts(None).is_err() {
                return;
            }
            let _ = route.serve(wire, bound_key);
        }
        DoorActor::Invitee(admitted_invitee) => {
            if wire.handshake_hello().is_err() || wire.stream().set_timeouts(None).is_err() {
                return;
            }
            let _ = route.serve_invitee(wire, admitted_invitee);
        }
        DoorActor::Peer(admitted_peer) => {
            if let Some(given) = given {
                S::serve_peer_link(wire, admitted_peer.peer(), admitted_peer.key(), given);
            }
        }
        DoorActor::MachineJoin(admitted_machine) => {
            if wire.handshake_hello().is_err() || wire.stream().set_timeouts(None).is_err() {
                return;
            }
            let _ = route.serve_machine_join(wire, admitted_machine);
        }
    }
}

enum DoorActor {
    Bound(BoundKey),
    Invitee(AdmittedInvitee),
    Peer(AdmittedPeer),
    MachineJoin(AdmittedMachineJoin),
}

fn verify_upgrade_request(
    req: UpgradeRequest<'_>,
    call: CallId,
    channel: ChannelProofKind<'_>,
    challenge_guard: &mut ChallengeGuard<'_>,
    auth: &WsAuthClient,
) -> Result<DoorActor, AuthDenied> {
    let has_standing = req.request().headers().contains_key(PROOF_HEADER);
    let has_invitee = req.request().headers().contains_key(INVITE_PROOF_HEADER);
    let has_machine_join = req
        .request()
        .headers()
        .contains_key(MACHINE_JOIN_PROOF_HEADER);
    let has_peer = req.request().headers().contains_key(PEER_PROOF_HEADER);
    if usize::from(has_standing)
        + usize::from(has_invitee)
        + usize::from(has_machine_join)
        + usize::from(has_peer)
        > 1
    {
        return Err(AuthDenied::new("conflicting proof headers"));
    }
    if has_peer {
        let ChannelProofKind::Sealed(binding, salt) = channel else {
            return Err(AuthDenied::with_refusal_word(Refusal::new(
                Name::new(WS_PEER_SEAL_REQUIRED),
                "peer links require a sealed TLS 1.3 outside-door connection",
            )));
        };
        let proof = decode_peer_proof_header(req)?;
        challenge_guard.disarm();
        auth.bind_peer(call, binding.clone(), salt, proof)
            .map(DoorActor::Peer)
    } else if has_machine_join {
        let proof = decode_machine_join_proof_header(req)?;
        let channel_binding = match channel {
            ChannelProofKind::Plain => None,
            ChannelProofKind::Sealed(binding, _) => Some(*binding.as_bytes()),
        };
        challenge_guard.disarm();
        auth.bind_machine_join(call, proof, channel_binding)
            .map(DoorActor::MachineJoin)
    } else if has_invitee {
        let proof = decode_invite_proof_header(req)?;
        let channel_binding = match channel {
            ChannelProofKind::Plain => None,
            ChannelProofKind::Sealed(binding, _) => Some(*binding.as_bytes()),
        };
        challenge_guard.disarm();
        auth.bind_invitee(call, proof, channel_binding)
            .map(DoorActor::Invitee)
    } else {
        let presented = decode_proof_header(req, channel)?;
        challenge_guard.disarm();
        auth.bind(call, presented).map(DoorActor::Bound)
    }
}

fn decode_peer_proof_header(req: UpgradeRequest<'_>) -> Result<PeerLinkProof, AuthDenied> {
    let mut headers = req.request().headers().get_all(PEER_PROOF_HEADER).iter();
    let Some(first) = headers.next() else {
        return Err(AuthDenied::new("missing X-Oneiron-Peer-Proof header"));
    };
    if headers.next().is_some() {
        return Err(AuthDenied::new("duplicate X-Oneiron-Peer-Proof header"));
    }
    let raw = first
        .to_str()
        .map_err(|_| AuthDenied::new("non-ascii X-Oneiron-Peer-Proof header"))?;
    let bytes = core_base::hex::decode_vec(raw)
        .ok_or_else(|| AuthDenied::new("invalid hex in X-Oneiron-Peer-Proof"))?;
    serde_json::from_slice::<PeerLinkProof>(&bytes)
        .map_err(|_| AuthDenied::new("malformed peer link proof"))
}

fn decode_machine_join_proof_header(
    req: UpgradeRequest<'_>,
) -> Result<MachineJoinProof, AuthDenied> {
    let mut headers = req
        .request()
        .headers()
        .get_all(MACHINE_JOIN_PROOF_HEADER)
        .iter();
    let Some(first) = headers.next() else {
        return Err(AuthDenied::new(
            "missing X-Oneiron-Machine-Join-Proof header",
        ));
    };
    if headers.next().is_some() {
        return Err(AuthDenied::new(
            "duplicate X-Oneiron-Machine-Join-Proof header",
        ));
    }
    let raw = first
        .to_str()
        .map_err(|_| AuthDenied::new("non-ascii X-Oneiron-Machine-Join-Proof header"))?;
    let bytes = core_base::hex::decode_vec(raw)
        .ok_or_else(|| AuthDenied::new("invalid hex in X-Oneiron-Machine-Join-Proof"))?;
    serde_json::from_slice::<MachineJoinProof>(&bytes)
        .map_err(|_| AuthDenied::new("malformed machine join proof"))
}

fn decode_invite_proof_header(req: UpgradeRequest<'_>) -> Result<InviteeProof, AuthDenied> {
    let mut headers = req.request().headers().get_all(INVITE_PROOF_HEADER).iter();
    let Some(first) = headers.next() else {
        return Err(AuthDenied::new("missing X-Oneiron-Invite-Proof header"));
    };
    if headers.next().is_some() {
        return Err(AuthDenied::new("duplicate X-Oneiron-Invite-Proof header"));
    }
    let raw = first
        .to_str()
        .map_err(|_| AuthDenied::new("non-ascii X-Oneiron-Invite-Proof header"))?;
    let bytes = zeroize::Zeroizing::new(
        core_base::hex::decode_vec(raw)
            .ok_or_else(|| AuthDenied::new("invalid hex in X-Oneiron-Invite-Proof"))?,
    );
    serde_json::from_slice::<InviteeProof>(&bytes)
        .map_err(|_| AuthDenied::new("malformed invitee proof"))
}

fn decode_proof_header(
    req: UpgradeRequest<'_>,
    channel: ChannelProofKind<'_>,
) -> Result<Presented, AuthDenied> {
    let mut headers = req.request().headers().get_all(PROOF_HEADER).iter();
    let Some(first) = headers.next() else {
        return Err(AuthDenied::new("missing X-Oneiron-Proof header"));
    };
    if headers.next().is_some() {
        return Err(AuthDenied::new("duplicate X-Oneiron-Proof header"));
    }
    let raw = first
        .to_str()
        .map_err(|_| AuthDenied::new("non-ascii X-Oneiron-Proof header"))?;
    let bytes = core_base::hex::decode_vec(raw)
        .ok_or_else(|| AuthDenied::new("invalid hex in X-Oneiron-Proof"))?;
    let caller: Caller =
        serde_json::from_slice(&bytes).map_err(|_| AuthDenied::new("malformed caller proof"))?;
    if caller.second.is_some() {
        return Err(AuthDenied::new(
            "kit proof is not accepted for WebSocket key binding",
        ));
    }
    Ok(match channel {
        ChannelProofKind::Plain => Presented::Key {
            key: caller.key,
            signature: caller.signature,
        },
        ChannelProofKind::Sealed(binding, _) => Presented::SealedKey {
            key: caller.key,
            signature: caller.signature,
            channel_binding: *binding.as_bytes(),
        },
    })
}

/// Blocks until either the listener socket or the shutdown waker becomes readable.
#[allow(unsafe_code)] // one libc::poll call over a stack-allocated two-element pollfd array
fn poll_accept_or_wake(listener_fd: RawFd, wake_fd: RawFd) -> io::Result<()> {
    let mut fds = [listener_fd, wake_fd].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    // SAFETY: `fds` holds two initialized `pollfd` entries valid for the duration of `poll`.
    while unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
    Ok(())
}

/// Returns `Ok(true)` if `fd` becomes readable or hung up within `wait`, `Ok(false)` on timeout.
#[allow(unsafe_code)] // one libc::poll call over a single stack-allocated pollfd
fn poll_readable(fd: RawFd, wait: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + wait;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let timeout_ms = i32::try_from(remaining.as_millis()).unwrap_or(i32::MAX);
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `pfd` is a valid initialized `pollfd` for the duration of the call.
        let rc = unsafe { libc::poll(&raw mut pfd, 1, timeout_ms) };
        if rc > 0 {
            return Ok(true);
        }
        if rc == 0 {
            return Ok(false);
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::{OwnKey, ask, door_in, fresh_name, read_ws_door};
    use crate::{Host, Opening};
    use core_gate::core_body::part_a::setting::{SET, SlotValue};
    use core_gate::core_body::part_b::checkin::{ANSWER, OPEN_ASKS};
    use core_gate::core_body::part_b::grant::GIVE;
    use core_gate::core_body::part_b::people::{ACCEPT, ENROL_KEY, INVITE, InviteArgs, READ_OWN};
    use core_grant::fold::Give;
    use core_grant::{GrantKind, Reach};
    use core_machine::KEY_WS_LISTEN;
    use core_pack_api::decls::grant::{Holder, powers};
    use core_pack_api::decls::setting::Value as SettingValue;
    use core_people::PersonKind;
    use core_setting::SettingPlace;
    use host_door_client::ws::Wire as ClientWire;
    use serde_json::{Value, json};

    const WAIT: Duration = Duration::from_secs(30);

    fn owner_act(door: &Path, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "call": fresh_name()});
        for _ in 0..20 {
            let answer = ask(door, "call", &params).expect("door answers");
            match answer["result"]["answer"].as_str() {
                Some("done") => return answer["result"]["output"].clone(),
                Some("held") => {
                    let asks =
                        ask(door, "call", &json!({"verb": OPEN_ASKS.as_str()})).expect("open asks");
                    for open in asks["result"]["output"].as_array().expect("asks array") {
                        let yes = json!({
                            "ask": open["ask"],
                            "reply": "ApproveOnce",
                            "proof": "ConfirmByHand",
                            "effect": open["effect"],
                        });
                        ask(door, "call", &json!({"verb": ANSWER.as_str(), "args": yes}))
                            .expect("confirm ask");
                    }
                }
                _ => panic!("{verb}: {answer}"),
            }
        }
        panic!("{verb}: never done");
    }

    fn wait_door(door: &Path) {
        let start = Instant::now();
        while UnixStream::connect(door).is_err() {
            assert!(start.elapsed() < WAIT, "door never appeared");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn failed_bind_keeps_host_serving_and_unix_ws_setting_rebinds_and_cleans_up() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("data");
        let keys = dir.path().join("keys");
        let door = door_in(&keys);
        let opening = Opening {
            first_person: "Ann".into(),
            ..Opening::on_this_machine(data, keys.clone())
        };
        let mut host = Host::open(opening).expect("open host");

        // Enrol a caller key for WS RPC verification.
        let member_dir = dir.path().join("mia");
        let mia_key = OwnKey::make(&member_dir).expect("mia key");

        let door_c = door.clone();
        let keys_c = keys.clone();
        let unix_ws = dir.path().join("custom-ws.sock");
        let unix_ws_c = unix_ws.clone();

        thread::scope(|scope| {
            let client = scope.spawn(move || {
                wait_door(&door_c);

                // Default listener is up with nothing configured.
                let status = ask(&door_c, "status", &json!({})).expect("status")["result"].clone();
                let default_addr = read_ws_door(&keys_c).expect("ws-door written");
                assert_eq!(status["ws_door"], json!(default_addr));
                let machine_id: core_base::fingerprint::Id =
                    serde_json::from_value(status["machine"].clone()).expect("machine id");
                let vault_id = serde_json::from_value(status["vault"].clone()).expect("vault id");

                // Invite Mia and enrol her key.
                let invited = owner_act(
                    &door_c,
                    INVITE.as_str(),
                    json!(InviteArgs {
                        kind: PersonKind::Human,
                        label: "Mia".into(),
                        lasts: 86_400_000,
                        by_link: false,
                        asks_account: false,
                    }),
                );
                owner_act(
                    &door_c,
                    ACCEPT.as_str(),
                    json!({"invitation": invited["invitation"]}),
                );
                let mia_person = serde_json::from_value(invited["person"].clone()).expect("person");
                owner_act(
                    &door_c,
                    ENROL_KEY.as_str(),
                    json!(mia_key.enrol_args(vault_id, mia_person)),
                );
                owner_act(
                    &door_c,
                    GIVE.as_str(),
                    json!(Give::new(
                        Holder::person(mia_person),
                        None,
                        [powers::READ].into_iter().collect(),
                        Reach::Vault,
                        GrantKind::Ordinary,
                    )),
                );

                // 1. Set machine.ws_listen to an occupied TCP port: bind fails, logged, host stays up!
                let blocker = TcpListener::bind("127.0.0.1:0").expect("blocker");
                let occupied = blocker.local_addr().expect("occupied addr").to_string();
                owner_act(
                    &door_c,
                    SET.as_str(),
                    json!(SlotValue {
                        key: KEY_WS_LISTEN,
                        place: SettingPlace::Machine(machine_id),
                        value: SettingValue::Text(occupied),
                    }),
                );
                let after_fail =
                    ask(&door_c, "status", &json!({})).expect("host still answers")["result"]
                        .clone();
                assert!(after_fail["ws_door"].is_null());
                assert!(!ws_door_in(&keys_c).exists());
                drop(blocker);

                // 2. Rebind live to a Unix socket path: binds cleanly and serves WS RPC!
                owner_act(
                    &door_c,
                    SET.as_str(),
                    json!(SlotValue {
                        key: KEY_WS_LISTEN,
                        place: SettingPlace::Machine(machine_id),
                        value: SettingValue::Text(unix_ws_c.to_string_lossy().into_owned()),
                    }),
                );
                assert_eq!(
                    read_ws_door(&keys_c).expect("unix ws-door"),
                    unix_ws_c.to_string_lossy()
                );
                let stream = UnixStream::connect(&unix_ws_c).expect("connect unix ws");
                let mut wire = ClientWire::open_with_options(
                    stream,
                    "ws://localhost/door",
                    Some("https://app.example"),
                    &mia_key,
                    None,
                )
                .expect("unix ws handshake");
                let req = json!({"verb": READ_OWN.as_str(), "call": "unix-ws-read"}).to_string();
                let reply = wire.call(&mia_key, 1, req.as_bytes()).expect("unix ws rpc");
                let reply: Value = serde_json::from_slice(&reply).expect("json reply");
                assert_eq!(reply["result"]["answer"], "done");
                assert_eq!(reply["result"]["output"], json!(mia_person));
                wire.close().expect("close wire");

                // Stop host: both ws-door and Unix WS socket are cleaned up.
                let _ = ask(&door_c, "stop", &json!({}));
            });

            host.serve(&door).expect("host serves cleanly");
            client.join().expect("client finishes");
        });

        assert!(!ws_door_in(&keys).exists(), "ws-door removed on stop");
        assert!(!unix_ws.exists(), "unix ws socket removed on stop");
    }

    #[test]
    fn sealed_upgrade_call_id_matches_gate_call_id() {
        let server_cfg = build_tls_server_config().expect("server tls config");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let mut conn = ServerConnection::new(server_cfg).expect("server conn");
            while conn.is_handshaking() {
                conn.complete_io(&mut sock).expect("server hs");
            }
            ChannelBinding::from_server(&conn).expect("server binding")
        });
        let (_client_tls, client_binding) =
            host_door_client::ws::SealedStream::connect_tcp(&addr.to_string(), Some(WAIT))
                .expect("client hs");
        let server_binding = server.join().expect("server join");
        assert_eq!(client_binding, server_binding);
        let salt = [0x42u8; 32];
        let from_binding = server_binding.upgrade_call_id(&salt);
        let from_call_id = CallId::of(&[b"ws.upgrade.tls", &salt, server_binding.as_bytes()]).0;
        assert_eq!(from_binding, from_call_id);
    }
}
