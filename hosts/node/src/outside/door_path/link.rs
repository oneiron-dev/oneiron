//! Persistent, mutually authenticated, TLS 1.3-sealed peer links over the outside WebSocket door.
//!
//! One dialled TCP (or outer-TLS `wss://`) connection carries hand-overs (`Port::send`/`take`) and
//! on-demand shallow reads (`PeerFetchPort::fetch_read`) in BOTH directions:
//! - Only one of the two machines needs a reachable network address (`--peer <machine>=<addr>`).
//! - Both ends prove their machine signing key bound to THIS TLS 1.3 RFC 9266 channel binding
//!   (`host_door_client::ws::{SealedGreeting, PeerLinkProof}`) and verify vault membership via the
//!   Gate before switching protocols or moving a single byte.
//! - Every send/receive runs on its own nonblocking `poll(2)` link thread so neither machine's door
//!   loop ever blocks on network I/O or a dropped connection.
//! - On drop, the dialling side redials automatically paced by the machine Setting
//!   `machine.peer_redial_ms` (default 500 ms) with no fixed retry cap.

use super::Given;
use core_machine::{MachineId, PEER_REDIAL_DEFAULT_MS};
use core_secret::{PublicKey, PurposeSigner};
use host_door_client::REFUSAL_HEADER;
use host_door_client::ws::{
    ChannelBinding, PEER_PROOF_HEADER, PeerLinkProof, ProvedDoor, SealedStream, WsRefusal,
    read_and_verify_peer_greeting,
};
use rustls::client::Resumption;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tungstenite::client::{IntoClientRequest, client_with_config};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Error as WsError, HandshakeError, Message, WebSocket};

/// Handshake and TCP connect timeout for one outbound peer-link dial attempt.
const DIAL_TIMEOUT: Duration = Duration::from_secs(10);

/// Parsed destination of one `--peer <machine>=<door>` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerTarget {
    /// Local Unix domain socket (existing door-to-door or SSH forward path).
    Unix(PathBuf),
    /// Remote outside WebSocket door reached over TCP (always sealed with the seal row's TLS 1.3
    /// RPK + mutual channel-bound proof; `wss://` also supports outer WebPKI TLS as a carrier).
    Network(NetworkPeer),
}

/// Network outside-door address for one peer machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkPeer {
    /// TCP `host:port` to connect to (with IPv6 brackets when IPv6).
    pub connect: String,
    /// Hostname or bare IP address (no port, no IPv6 brackets), used for outer TLS SNI.
    pub host: String,
    /// WebSocket upgrade URI sent inside the sealed TLS 1.3 channel.
    pub uri: String,
    /// True when explicitly configured as `wss://`: allows outer WebPKI TLS as a carrier only if
    /// the far endpoint speaks X.509 WebPKI TLS rather than direct RFC 7250 Raw Public Keys.
    pub allow_outer_tls: bool,
}

impl PeerTarget {
    /// Parses one `<door>` value from `--peer <machine>=<door>` or [`super::DoorPath::peer`].
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("peer door address is empty".into());
        }
        if trimmed.chars().any(char::is_control) {
            return Err("peer door address contains control characters".into());
        }
        if let Some(rest) = trimmed.strip_prefix("unix:") {
            if rest.is_empty() {
                return Err("unix: peer door path is empty".into());
            }
            return Ok(Self::Unix(PathBuf::from(rest)));
        }
        if let Some(rest) = trimmed.strip_prefix("wss://") {
            return parse_ws_url(rest, 443, true).map(Self::Network);
        }
        if let Some(rest) = trimmed.strip_prefix("ws://") {
            return parse_ws_url(rest, 80, false).map(Self::Network);
        }
        if trimmed.contains("://") {
            return Err(format!(
                "unsupported peer door scheme (use a Unix socket path, host:port, ws:// or wss://): {trimmed}"
            ));
        }
        if trimmed.starts_with('/') || trimmed.starts_with("./") || trimmed.starts_with("../") {
            return Ok(Self::Unix(PathBuf::from(trimmed)));
        }
        if let Ok(addr) = trimmed.parse::<SocketAddr>() {
            let connect = addr.to_string();
            let host = addr.ip().to_string();
            let uri = format!("wss://{connect}/door");
            return Ok(Self::Network(NetworkPeer {
                connect,
                host,
                uri,
                allow_outer_tls: false,
            }));
        }
        if !trimmed.contains('/')
            && !trimmed.chars().any(char::is_whitespace)
            && let Some((host, port)) = split_host_port(trimmed)
        {
            let connect = format_connect(&host, port);
            let uri = format!("wss://{connect}/door");
            return Ok(Self::Network(NetworkPeer {
                connect,
                host,
                uri,
                allow_outer_tls: false,
            }));
        }
        Ok(Self::Unix(PathBuf::from(trimmed)))
    }
}

fn parse_ws_url(
    rest: &str,
    default_port: u16,
    allow_outer_tls: bool,
) -> Result<NetworkPeer, String> {
    if rest.chars().any(char::is_whitespace) {
        return Err("peer door URL contains whitespace".into());
    }
    let (authority, path) = match rest.find('/') {
        Some(pos) => (&rest[..pos], &rest[pos..]),
        None => (rest, "/door"),
    };
    if authority.is_empty() {
        return Err("peer door URL names no host".into());
    }
    let (host, port) = parse_authority(authority, default_port)?;
    let connect = format_connect(&host, port);
    let uri = format!("wss://{authority}{path}");
    Ok(NetworkPeer {
        connect,
        host,
        uri,
        allow_outer_tls,
    })
}

fn parse_authority(authority: &str, default_port: u16) -> Result<(String, u16), String> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            return Err(format!(
                "unclosed IPv6 bracket in peer door address: {authority}"
            ));
        };
        let host = &after_open[..close];
        if host.is_empty() {
            return Err(format!("empty IPv6 host in peer door address: {authority}"));
        }
        let tail = &after_open[close + 1..];
        let port = if tail.is_empty() {
            default_port
        } else if let Some(port_str) = tail.strip_prefix(':') {
            parse_port(port_str, authority)?
        } else {
            return Err(format!(
                "invalid IPv6 authority in peer door address: {authority}"
            ));
        };
        return Ok((host.to_owned(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port_str)) if !host.contains(':') => {
            if host.is_empty() {
                return Err(format!("empty host in peer door address: {authority}"));
            }
            let port = parse_port(port_str, authority)?;
            Ok((host.to_owned(), port))
        }
        Some(_) => Err(format!(
            "IPv6 peer door address must enclose the host in brackets: {authority}"
        )),
        None => Ok((authority.to_owned(), default_port)),
    }
}

fn split_host_port(raw: &str) -> Option<(String, u16)> {
    if let Some(after_open) = raw.strip_prefix('[') {
        let close = after_open.find(']')?;
        let host = &after_open[..close];
        let port_str = after_open[close + 1..].strip_prefix(':')?;
        let port: u16 = port_str.parse().ok().filter(|&p| p > 0)?;
        return (!host.is_empty()).then(|| (host.to_owned(), port));
    }
    let (host, port_str) = raw.rsplit_once(':')?;
    if host.is_empty() || host.contains(':') {
        return None;
    }
    let port: u16 = port_str.parse().ok().filter(|&p| p > 0)?;
    Some((host.to_owned(), port))
}

fn parse_port(port_str: &str, authority: &str) -> Result<u16, String> {
    port_str
        .parse::<u16>()
        .ok()
        .filter(|&p| p > 0)
        .ok_or_else(|| format!("invalid port in peer door address: {authority}"))
}

fn format_connect(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Wire frames exchanged over one mutually authenticated, TLS 1.3-sealed peer WebSocket connection.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum PeerWireMsg {
    /// One `Port::send` batch of Replica/host frames (in order).
    Units { frames: Vec<Vec<u8>> },
    /// On-demand `PeerFetchPort::fetch_read` request (postcard-encoded `PeerReadRequest`).
    FetchReq { id: u64, request: Vec<u8> },
    /// Reply to a [`PeerWireMsg::FetchReq`] (postcard-encoded `PeerReadResponse` or error text).
    FetchResp {
        id: u64,
        result: Result<Vec<u8>, String>,
    },
}

/// Direction of one established peer WebSocket link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkDir {
    Outbound,
    Inbound,
}

/// Transport stream underneath an established sealed peer WebSocket.
pub(crate) trait LinkStream: Read + Write {
    fn raw_fd(&self) -> RawFd;
    fn set_nonblocking(&self, on: bool) -> io::Result<()>;
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()>;
    fn try_clone_tcp(&self) -> io::Result<TcpStream>;
}

/// Client-side underlying transport inside [`SealedStream`]: either direct TCP to an outside door
/// or an outer WebPKI TLS carrier (`wss://` behind a TLS terminator, carrier only).
pub(crate) enum PeerTransport {
    Tcp(TcpStream),
    OuterTls(StreamOwned<ClientConnection, TcpStream>),
}

impl PeerTransport {
    fn tcp_ref(&self) -> &TcpStream {
        match self {
            Self::Tcp(s) => s,
            Self::OuterTls(s) => s.get_ref(),
        }
    }
}

impl Read for PeerTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(s) => s.read(buf),
            Self::OuterTls(s) => s.read(buf),
        }
    }
}

impl Write for PeerTransport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(s) => s.write(buf),
            Self::OuterTls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Tcp(s) => s.flush(),
            Self::OuterTls(s) => s.flush(),
        }
    }
}

impl AsRawFd for PeerTransport {
    fn as_raw_fd(&self) -> RawFd {
        self.tcp_ref().as_raw_fd()
    }
}

impl LinkStream for SealedStream<PeerTransport> {
    fn raw_fd(&self) -> RawFd {
        self.get_ref().as_raw_fd()
    }

    fn set_nonblocking(&self, on: bool) -> io::Result<()> {
        self.get_ref().tcp_ref().set_nonblocking(on)
    }

    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()> {
        let tcp = self.get_ref().tcp_ref();
        tcp.set_read_timeout(timeout)?;
        tcp.set_write_timeout(timeout)
    }

    fn try_clone_tcp(&self) -> io::Result<TcpStream> {
        self.get_ref().tcp_ref().try_clone()
    }
}

/// Callback for completing an inbound `PeerFetch` request on the door loop.
pub(crate) type PeerFetchReply = Box<dyn FnOnce(Result<Vec<u8>, String>) + Send>;

/// Callbacks wired by [`crate::Host::serve_with_sockets`] so peer links wake the door loop,
/// register connected peers, serve `PeerFetch` requests, and check Gate peer membership.
#[derive(Clone)]
pub(crate) struct PeerDoorHook {
    pub(crate) notify_linked: Arc<dyn Fn(MachineId) + Send + Sync>,
    pub(crate) wake_loop: Arc<dyn Fn() + Send + Sync>,
    pub(crate) serve_fetch: Arc<dyn Fn(MachineId, Vec<u8>, PeerFetchReply) + Send + Sync>,
    pub(crate) verify_peer: Arc<dyn Fn(MachineId, PublicKey) -> Result<(), String> + Send + Sync>,
}

enum LinkOut {
    Units(Vec<Vec<u8>>),
    FetchReq {
        id: u64,
        request: Vec<u8>,
    },
    FetchResp {
        id: u64,
        result: Result<Vec<u8>, String>,
    },
}

struct ActiveLink {
    id: u64,
    dir: LinkDir,
    out_tx: mpsc::Sender<LinkOut>,
    waker: UnixStream,
    shutdown: TcpStream,
    stop: Arc<AtomicBool>,
    pending_fetches: Arc<Mutex<BTreeMap<u64, mpsc::Sender<Result<Vec<u8>, String>>>>>,
    next_fetch_id: Arc<AtomicU64>,
}

impl ActiveLink {
    fn send_out(&self, item: LinkOut) -> Result<(), String> {
        if self.stop.load(Ordering::SeqCst) {
            return Err("the peer link is closed".into());
        }
        self.out_tx
            .send(item)
            .map_err(|_| "the peer link is closed".to_string())?;
        let _ = (&self.waker).write(&[0]);
        Ok(())
    }

    fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = (&self.waker).write(&[1]);
        let _ = self.shutdown.shutdown(Shutdown::Both);
    }
}

struct DialerRuntime {
    stop: Arc<AtomicBool>,
    wakers: Vec<UnixStream>,
    threads: Vec<JoinHandle<()>>,
}

/// Shared registry of configured network peers, live bidirectional peer links, the machine's
/// outside-door signing key, and the live redial pace (`machine.peer_redial_ms`).
pub(crate) struct PeerLinks {
    targets: Mutex<BTreeMap<MachineId, NetworkPeer>>,
    active: Mutex<BTreeMap<MachineId, Arc<ActiveLink>>>,
    next_id: AtomicU64,
    redial_ms: AtomicU64,
    stopped: AtomicBool,
    ws_door_signer: Mutex<Option<Arc<PurposeSigner>>>,
    hook: Mutex<Option<PeerDoorHook>>,
    runtime: Mutex<Option<DialerRuntime>>,
    #[cfg(test)]
    extra_outer_roots: Mutex<Vec<Vec<u8>>>,
}

impl Default for PeerLinks {
    fn default() -> Self {
        Self {
            targets: Mutex::new(BTreeMap::new()),
            active: Mutex::new(BTreeMap::new()),
            next_id: AtomicU64::new(1),
            redial_ms: AtomicU64::new(PEER_REDIAL_DEFAULT_MS as u64),
            stopped: AtomicBool::new(false),
            ws_door_signer: Mutex::new(None),
            hook: Mutex::new(None),
            runtime: Mutex::new(None),
            #[cfg(test)]
            extra_outer_roots: Mutex::new(Vec::new()),
        }
    }
}

impl PeerLinks {
    pub(crate) fn set_target(&self, peer: MachineId, target: NetworkPeer) {
        self.targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(peer, target);
    }

    pub(crate) fn remove_target(&self, peer: MachineId) {
        self.targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&peer);
    }

    pub(crate) fn has_target(&self, peer: MachineId) -> bool {
        self.targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&peer)
    }

    pub(crate) fn set_ws_door_signer(&self, signer: Option<PurposeSigner>) {
        let became_some = signer.is_some();
        *self
            .ws_door_signer
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = signer.map(Arc::new);
        if became_some {
            self.wake_dialers();
        }
    }

    pub(crate) fn ws_door_signer(&self) -> Option<Arc<PurposeSigner>> {
        self.ws_door_signer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn ws_door_machine(&self) -> Option<MachineId> {
        self.ws_door_signer()
            .map(|s| MachineId::of_key(&s.public()))
    }

    pub(crate) fn ws_door_key(&self) -> Option<PublicKey> {
        self.ws_door_signer().map(|s| s.public())
    }

    pub(crate) fn set_redial_ms(&self, ms: u64) {
        let effective = if ms == 0 {
            PEER_REDIAL_DEFAULT_MS as u64
        } else {
            ms
        };
        let prev = self.redial_ms.swap(effective, Ordering::SeqCst);
        if effective != prev {
            self.wake_dialers();
        }
    }

    pub(crate) fn redial_ms(&self) -> u64 {
        self.redial_ms.load(Ordering::SeqCst)
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub(crate) fn is_connected(&self, peer: MachineId) -> bool {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&peer)
    }

    pub(crate) fn connected_peers(&self) -> Vec<MachineId> {
        self.active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .copied()
            .collect()
    }

    /// Immediately closes any active peer link to `peer` (e.g., when `peer` is removed from the
    /// vault).
    pub(crate) fn disconnect(&self, peer: MachineId) {
        let removed = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&peer);
        if let Some(link) = removed {
            link.close();
        }
    }

    /// Starts one background dialer thread per configured [`NetworkPeer`] target and wires `hook`
    /// for door notifications.
    pub(crate) fn start(&self, given: Given, hook: PeerDoorHook) {
        self.stop();
        self.stopped.store(false, Ordering::SeqCst);
        *self.hook.lock().unwrap_or_else(PoisonError::into_inner) = Some(hook);

        let targets: Vec<(MachineId, NetworkPeer)> = self
            .targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(m, t)| (*m, t.clone()))
            .collect();
        if targets.is_empty() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut wakers = Vec::with_capacity(targets.len());
        let mut threads = Vec::with_capacity(targets.len());
        for (peer, target) in targets {
            let Ok((wake_rx, waker)) = UnixStream::pair() else {
                continue;
            };
            let _ = wake_rx.set_nonblocking(true);
            let _ = waker.set_nonblocking(true);
            wakers.push(waker);
            let stop_c = Arc::clone(&stop);
            let given_c = given.clone();
            threads.push(thread::spawn(move || {
                run_dialer(peer, target, given_c, wake_rx, stop_c);
            }));
        }
        *self.runtime.lock().unwrap_or_else(PoisonError::into_inner) = Some(DialerRuntime {
            stop,
            wakers,
            threads,
        });
    }

    /// Stops all dialer threads and closes every active bidirectional peer link cleanly.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let active: Vec<Arc<ActiveLink>> =
            std::mem::take(&mut *self.active.lock().unwrap_or_else(PoisonError::into_inner))
                .into_values()
                .collect();
        for link in active {
            link.close();
        }
        let runtime = self
            .runtime
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(rt) = runtime {
            rt.stop.store(true, Ordering::SeqCst);
            for waker in &rt.wakers {
                let _ = (&*waker).write(&[1]);
            }
            for handle in rt.threads {
                let _ = handle.join();
            }
        }
        *self.hook.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn wake_dialers(&self) {
        if let Some(rt) = self
            .runtime
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            for waker in &rt.wakers {
                let _ = (&*waker).write(&[0]);
            }
        }
    }

    /// Sends `frames` over the active bidirectional link to `peer`, returning `Err(frames)`
    /// without cloning when no live link exists for `peer` right now.
    pub(crate) fn try_send_units(
        &self,
        peer: MachineId,
        frames: Vec<Vec<u8>>,
    ) -> Result<Result<(), String>, Vec<Vec<u8>>> {
        let Some(link) = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&peer)
            .cloned()
        else {
            return Err(frames);
        };
        if frames.is_empty() {
            return Ok(if link.stop.load(Ordering::SeqCst) {
                Err("the peer link is closed".into())
            } else {
                Ok(())
            });
        }
        Ok(link.send_out(LinkOut::Units(frames)))
    }

    /// Executes one `PeerFetchPort::fetch_read` over the active bidirectional link to `peer`,
    /// returning `None` when no live link exists for `peer` right now.
    pub(crate) fn try_fetch_read(
        &self,
        peer: MachineId,
        request: &core_gate::host::PeerReadRequest,
        timeout: Duration,
    ) -> Option<Result<core_gate::host::PeerReadResponse, String>> {
        let link = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&peer)
            .cloned()?;
        let req_bytes = match postcard::to_allocvec(request) {
            Ok(b) => b,
            Err(e) => return Some(Err(e.to_string())),
        };
        let id = link.next_fetch_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        link.pending_fetches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, tx);
        if let Err(why) = link.send_out(LinkOut::FetchReq {
            id,
            request: req_bytes,
        }) {
            link.pending_fetches
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            return Some(Err(why));
        }
        let resp = match rx.recv_timeout(timeout) {
            Ok(Ok(bytes)) => postcard::from_bytes(&bytes)
                .map_err(|e| format!("peer_read response does not decode: {e}")),
            Ok(Err(why)) => Err(why),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                link.pending_fetches
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&id);
                Err("peer_read over peer link timed out".into())
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("the peer link closed before answering peer_read".into())
            }
        };
        Some(resp)
    }

    #[allow(clippy::too_many_arguments)]
    fn install(
        &self,
        peer: MachineId,
        dir: LinkDir,
        me: Option<MachineId>,
        out_tx: mpsc::Sender<LinkOut>,
        waker: UnixStream,
        shutdown: TcpStream,
        stop: Arc<AtomicBool>,
        pending_fetches: Arc<Mutex<BTreeMap<u64, mpsc::Sender<Result<Vec<u8>, String>>>>>,
        next_fetch_id: Arc<AtomicU64>,
    ) -> Option<u64> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let link = Arc::new(ActiveLink {
            id,
            dir,
            out_tx,
            waker,
            shutdown,
            stop,
            pending_fetches,
            next_fetch_id,
        });
        let replaced = {
            let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(existing) = active.get(&peer)
                && existing.dir != dir
                && let Some(me) = me
            {
                // Simultaneous dial from both sides: deterministically keep the connection
                // dialled by the smaller MachineId so both ends keep the exact same socket.
                let new_dialer_is_me = dir == LinkDir::Outbound;
                let keep_new = if new_dialer_is_me {
                    me < peer
                } else {
                    peer < me
                };
                if !keep_new {
                    return None;
                }
            }
            active.insert(peer, link)
        };
        if let Some(old) = replaced {
            old.close();
        }
        let hook = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            (hook.notify_linked)(peer);
        }
        Some(id)
    }

    fn remove(&self, peer: MachineId, id: u64) {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if active.get(&peer).is_some_and(|cur| cur.id == id) {
            active.remove(&peer);
        }
    }

    fn wake_door_loop(&self) {
        let hook = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            (hook.wake_loop)();
        }
    }

    fn submit_fetch(&self, peer: MachineId, req_bytes: Vec<u8>, reply: PeerFetchReply) {
        let hook = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            (hook.serve_fetch)(peer, req_bytes, reply);
        } else {
            reply(Err("host door loop is not running".into()));
        }
    }

    fn verify_peer_membership(&self, peer: MachineId, key: PublicKey) -> Result<(), String> {
        let hook = self
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match hook {
            Some(hook) => (hook.verify_peer)(peer, key),
            None => Ok(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn add_outer_tls_root(&self, root_der: Vec<u8>) {
        self.extra_outer_roots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(root_der);
    }

    fn outer_tls_config(&self) -> io::Result<Arc<ClientConfig>> {
        #[cfg(test)]
        {
            let extra = self
                .extra_outer_roots
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if !extra.is_empty() {
                return build_outer_tls_config(&extra);
            }
        }
        static DEFAULT: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
        let res = DEFAULT.get_or_init(|| build_outer_tls_config(&[]).map_err(|e| e.to_string()));
        match res {
            Ok(cfg) => Ok(Arc::clone(cfg)),
            Err(why) => Err(io::Error::other(why.clone())),
        }
    }
}

fn build_outer_tls_config(extra_roots: &[Vec<u8>]) -> io::Result<Arc<ClientConfig>> {
    let mut roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    for root in extra_roots {
        roots
            .add(CertificateDer::from(root.as_slice()))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| io::Error::other(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.resumption = Resumption::disabled();
    Ok(Arc::new(config))
}

fn connect_tcp(connect: &str) -> io::Result<TcpStream> {
    let mut last_err = None;
    let addrs: Vec<SocketAddr> = connect.to_socket_addrs()?.collect();
    if addrs.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            format!("no socket addresses resolved for {connect}"),
        ));
    }
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, DIAL_TIMEOUT) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                stream.set_read_timeout(Some(DIAL_TIMEOUT))?;
                stream.set_write_timeout(Some(DIAL_TIMEOUT))?;
                return Ok(stream);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("TCP connect failed")))
}

fn is_outer_tls_fallback_candidate(err: &io::Error) -> bool {
    err.get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
        .is_some()
        || matches!(
            err.kind(),
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
        )
}

/// Opens one mutually authenticated, sealed peer-link WebSocket to `target`, proving both
/// machines over THIS TLS 1.3 RFC 9266 channel binding.
///
/// For `wss://` addresses (`target.allow_outer_tls`), first dials direct seal-row TLS 1.3 RPK; if
/// the endpoint speaks standard WebPKI X.509 TLS (an outer TLS carrier), establishes outer WebPKI
/// TLS verified against `webpki-roots` and runs the seal row's TLS 1.3 RPK + mutual proof inside
/// it as a carrier only.
fn upgrade_peer_ws<S: Read + Write>(
    mut tls: SealedStream<S>,
    binding: ChannelBinding,
    uri: &str,
    expected_peer: MachineId,
    dialer_signer: &PurposeSigner,
) -> io::Result<(WebSocket<SealedStream<S>>, ProvedDoor)> {
    let (proved, salt) = read_and_verify_peer_greeting(&mut tls, &binding, expected_peer)?;
    let proof = PeerLinkProof::sign(dialer_signer, &binding, &salt, &proved);
    let proof_json =
        serde_json::to_vec(&proof).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let proof_hex = core_base::hex::encode(&proof_json);

    let mut request = uri
        .into_client_request()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    request.headers_mut().insert(
        PEER_PROOF_HEADER,
        proof_hex
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid peer proof header"))?,
    );
    let config = WebSocketConfig::default()
        .max_frame_size(None)
        .max_message_size(None);
    let (socket, response) = match client_with_config(request, tls, Some(config)) {
        Ok(pair) => pair,
        Err(HandshakeError::Failure(WsError::Http(resp))) => {
            if let Some(word) = resp
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|w| !w.is_empty())
            {
                return Err(
                    WsRefusal::new(word, "the outside door refused the peer link").into_io_error(),
                );
            }
            return Err(WsRefusal::new(
                "people.bad_proof",
                format!(
                    "the outside door refused the peer link (HTTP {})",
                    resp.status().as_u16()
                ),
            )
            .into_io_error());
        }
        Err(HandshakeError::Failure(WsError::Io(err))) => return Err(err),
        Err(err) => return Err(io::Error::new(io::ErrorKind::InvalidData, err.to_string())),
    };
    if response.headers().contains_key("Sec-WebSocket-Extensions") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unrequested WebSocket extension",
        ));
    }
    Ok((socket, proved))
}

pub(crate) fn dial_peer_link(
    target: &NetworkPeer,
    expected_peer: MachineId,
    dialer_signer: &PurposeSigner,
    links: &PeerLinks,
) -> io::Result<(WebSocket<SealedStream<PeerTransport>>, ProvedDoor)> {
    let tcp = connect_tcp(&target.connect)?;
    match SealedStream::connect(PeerTransport::Tcp(tcp)) {
        Ok((tls, binding)) => {
            upgrade_peer_ws(tls, binding, &target.uri, expected_peer, dialer_signer)
        }
        Err(err) if target.allow_outer_tls && is_outer_tls_fallback_candidate(&err) => {
            let outer_cfg = links.outer_tls_config()?;
            let server_name = ServerName::try_from(target.host.clone())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid TLS host"))?;
            let mut tcp = connect_tcp(&target.connect)?;
            let mut outer_conn = ClientConnection::new(outer_cfg, server_name)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            while outer_conn.is_handshaking() {
                match outer_conn.complete_io(&mut tcp) {
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            let outer_stream = PeerTransport::OuterTls(StreamOwned::new(outer_conn, tcp));
            let (tls, binding) = SealedStream::connect(outer_stream)?;
            upgrade_peer_ws(tls, binding, &target.uri, expected_peer, dialer_signer)
        }
        Err(err) => Err(err),
    }
}

fn run_dialer(
    peer: MachineId,
    target: NetworkPeer,
    given: Given,
    mut wake_rx: UnixStream,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::SeqCst) {
        let Some(signer) = given.links.ws_door_signer() else {
            wait_redial(&mut wake_rx, &given.links, &stop);
            continue;
        };
        if given.links.is_connected(peer) {
            wait_redial(&mut wake_rx, &given.links, &stop);
            continue;
        }
        if let Ok((ws, proved)) = dial_peer_link(&target, peer, &signer, &given.links)
            && given
                .links
                .verify_peer_membership(peer, proved.door_key())
                .is_ok()
        {
            run_peer_link(ws, peer, LinkDir::Outbound, &given);
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        wait_redial(&mut wake_rx, &given.links, &stop);
    }
}

fn wait_redial(wake_rx: &mut UnixStream, links: &PeerLinks, stop: &Arc<AtomicBool>) {
    let started = Instant::now();
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let target = Duration::from_millis(links.redial_ms());
        let Some(remaining) = target.checked_sub(started.elapsed()) else {
            return;
        };
        if remaining.is_zero() {
            return;
        }
        match poll_wake(wake_rx.as_raw_fd(), remaining) {
            Ok(true) => {
                while wake_rx.read(&mut [0u8; 64]).is_ok() {}
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                if started.elapsed() >= Duration::from_millis(links.redial_ms()) {
                    return;
                }
            }
            Ok(false) | Err(_) => return,
        }
    }
}

/// Runs the symmetric full-duplex nonblocking WebSocket pump for one mutually authenticated peer
/// link (used by BOTH the dialling side and the listening outside door).
pub(crate) fn run_peer_link<S: LinkStream>(
    mut ws: WebSocket<S>,
    peer: MachineId,
    dir: LinkDir,
    given: &Given,
) {
    if ws.get_ref().set_timeouts(None).is_err() || ws.get_ref().set_nonblocking(true).is_err() {
        return;
    }
    let Ok(shutdown) = ws.get_ref().try_clone_tcp() else {
        return;
    };
    let (out_tx, out_rx) = mpsc::channel::<LinkOut>();
    let Ok((mut wake_rx, waker)) = UnixStream::pair() else {
        return;
    };
    if wake_rx.set_nonblocking(true).is_err() || waker.set_nonblocking(true).is_err() {
        return;
    }
    let Ok(waker_for_active) = waker.try_clone() else {
        return;
    };
    let stop = Arc::new(AtomicBool::new(false));
    let pending_fetches: Arc<Mutex<BTreeMap<u64, mpsc::Sender<Result<Vec<u8>, String>>>>> =
        Arc::new(Mutex::new(BTreeMap::new()));
    let next_fetch_id = Arc::new(AtomicU64::new(1));

    let Some(link_id) = given.links.install(
        peer,
        dir,
        given.links.ws_door_machine(),
        out_tx.clone(),
        waker_for_active,
        shutdown,
        Arc::clone(&stop),
        Arc::clone(&pending_fetches),
        Arc::clone(&next_fetch_id),
    ) else {
        return;
    };

    struct LinkGuard<'a> {
        links: &'a PeerLinks,
        peer: MachineId,
        link_id: u64,
        pending_fetches: Arc<Mutex<BTreeMap<u64, mpsc::Sender<Result<Vec<u8>, String>>>>>,
    }
    impl Drop for LinkGuard<'_> {
        fn drop(&mut self) {
            self.links.remove(self.peer, self.link_id);
            self.pending_fetches
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
        }
    }
    let _guard = LinkGuard {
        links: &given.links,
        peer,
        link_id,
        pending_fetches: Arc::clone(&pending_fetches),
    };

    let mut want_write = false;
    let mut pending_msg: Option<Message> = None;
    let tcp_fd = ws.get_ref().raw_fd();
    let wake_fd = wake_rx.as_raw_fd();

    while !stop.load(Ordering::SeqCst) && !given.links.is_stopped() {
        if want_write && !flush_link(&mut ws, &mut want_write) {
            break;
        }
        if !want_write && !drain_outbound(&mut ws, &out_rx, &mut pending_msg, &mut want_write) {
            break;
        }
        let Some(made_progress) = drain_inbound(
            &mut ws,
            peer,
            given,
            &out_tx,
            &waker,
            &pending_fetches,
            &mut want_write,
        ) else {
            break;
        };
        if want_write && !flush_link(&mut ws, &mut want_write) {
            break;
        }
        if made_progress {
            continue;
        }
        if poll_link(tcp_fd, wake_fd, want_write, &mut wake_rx).is_err() {
            break;
        }
    }
}

fn flush_link<S: LinkStream>(ws: &mut WebSocket<S>, want_write: &mut bool) -> bool {
    loop {
        match ws.flush() {
            Ok(()) => {
                *want_write = false;
                return true;
            }
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                *want_write = true;
                return true;
            }
            Err(_) => return false,
        }
    }
}

fn encode_outbound(item: LinkOut) -> Option<Message> {
    let wire_msg = match item {
        LinkOut::Units(frames) => PeerWireMsg::Units { frames },
        LinkOut::FetchReq { id, request } => PeerWireMsg::FetchReq { id, request },
        LinkOut::FetchResp { id, result } => PeerWireMsg::FetchResp { id, result },
    };
    postcard::to_allocvec(&wire_msg)
        .ok()
        .map(|bytes| Message::Binary(bytes.into()))
}

fn drain_outbound<S: LinkStream>(
    ws: &mut WebSocket<S>,
    out_rx: &mpsc::Receiver<LinkOut>,
    pending_msg: &mut Option<Message>,
    want_write: &mut bool,
) -> bool {
    loop {
        let msg = match pending_msg.take() {
            Some(msg) => msg,
            None => match out_rx.try_recv() {
                Ok(item) => match encode_outbound(item) {
                    Some(msg) => msg,
                    None => return false,
                },
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            },
        };
        match ws.write(msg) {
            Ok(()) => {}
            Err(WsError::WriteBufferFull(unsent)) => {
                *pending_msg = Some(*unsent);
                *want_write = true;
                break;
            }
            Err(WsError::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                *want_write = true;
                break;
            }
            Err(_) => return false,
        }
    }
    flush_link(ws, want_write)
}

fn handle_inbound_msg(
    bytes: &[u8],
    peer: MachineId,
    given: &Given,
    out_tx: &mpsc::Sender<LinkOut>,
    waker: &UnixStream,
    pending_fetches: &Mutex<BTreeMap<u64, mpsc::Sender<Result<Vec<u8>, String>>>>,
) -> bool {
    let Ok(msg) = postcard::from_bytes::<PeerWireMsg>(bytes) else {
        return false;
    };
    match msg {
        PeerWireMsg::Units { frames } => {
            if !frames.is_empty() {
                given.put(peer, frames);
                given.links.wake_door_loop();
            }
        }
        PeerWireMsg::FetchReq { id, request } => {
            let out_tx_c = out_tx.clone();
            let waker_c = waker.try_clone().ok();
            let reply: PeerFetchReply = Box::new(move |result| {
                if out_tx_c.send(LinkOut::FetchResp { id, result }).is_ok()
                    && let Some(w) = waker_c
                {
                    let _ = (&w).write(&[0]);
                }
            });
            given.links.submit_fetch(peer, request, reply);
        }
        PeerWireMsg::FetchResp { id, result } => {
            if let Some(tx) = pending_fetches
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id)
            {
                let _ = tx.send(result);
            }
        }
    }
    true
}

fn drain_inbound<S: LinkStream>(
    ws: &mut WebSocket<S>,
    peer: MachineId,
    given: &Given,
    out_tx: &mpsc::Sender<LinkOut>,
    waker: &UnixStream,
    pending_fetches: &Mutex<BTreeMap<u64, mpsc::Sender<Result<Vec<u8>, String>>>>,
    want_write: &mut bool,
) -> Option<bool> {
    let mut made_progress = false;
    loop {
        match ws.read() {
            Ok(Message::Binary(bytes)) => {
                made_progress = true;
                if !handle_inbound_msg(&bytes, peer, given, out_tx, waker, pending_fetches) {
                    return None;
                }
            }
            Ok(Message::Ping(_)) => {
                *want_write = true;
                made_progress = true;
            }
            Ok(Message::Pong(_)) => {
                made_progress = true;
            }
            Ok(Message::Close(_)) => {
                let _ = ws.flush();
                return None;
            }
            Ok(Message::Text(_) | Message::Frame(_)) => return None,
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                return Some(made_progress);
            }
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
}

#[allow(unsafe_code)] // one libc::poll call on a stack-allocated two-element pollfd array
fn poll_link(
    tcp_fd: RawFd,
    wake_fd: RawFd,
    want_write: bool,
    wake_rx: &mut UnixStream,
) -> io::Result<()> {
    let tcp_events = if want_write {
        libc::POLLIN | libc::POLLOUT
    } else {
        libc::POLLIN
    };
    let mut fds = [
        libc::pollfd {
            fd: tcp_fd,
            events: tcp_events,
            revents: 0,
        },
        libc::pollfd {
            fd: wake_fd,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    // SAFETY: `fds` holds two initialized `pollfd` entries valid for the duration of `poll`.
    while unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
    if fds[1].revents != 0 {
        while wake_rx.read(&mut [0u8; 64]).is_ok() {}
    }
    Ok(())
}

#[allow(unsafe_code)] // one libc::poll call on a single stack-allocated pollfd
fn poll_wake(wake_fd: RawFd, wait: Duration) -> io::Result<bool> {
    let timeout_ms = i32::try_from(wait.as_millis()).unwrap_or(i32::MAX);
    let mut pfd = libc::pollfd {
        fd: wake_fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pfd` is a valid initialized `pollfd` for the duration of `poll`.
    loop {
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
    use crate::door::{ask, door_in, fresh_name, read_ws_door};
    use crate::outside::{DoorPath, SharedPath};
    use crate::{Host, Opening};
    use core_base::hex;
    use host_door_client::ws::{
        PEER_PROOF_HEADER, PeerLinkProof, WS_PEER_SEAL_REQUIRED, connect_peer_stream, refusal_word,
    };
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, IsCa, Issuer as CaIssuer, KeyPair,
        KeyUsagePurpose,
    };
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ServerConfig, ServerConnection};
    use serde_json::{Value, json};
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::path::Path;
    use tungstenite::client::IntoClientRequest;

    const WAIT: Duration = Duration::from_secs(30);

    fn wait_door(door: &Path) {
        let start = Instant::now();
        while UnixStream::connect(door).is_err() {
            assert!(start.elapsed() < WAIT, "door never appeared");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn owner_act(door: &Path, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "call": fresh_name()});
        for _ in 0..20 {
            let answer = ask(door, "call", &params).expect("door answers");
            match answer["result"]["answer"].as_str() {
                Some("done") => return answer["result"]["output"].clone(),
                Some("held") => {
                    let asks =
                        ask(door, "call", &json!({"verb": "checkin.open_asks"})).expect("asks");
                    for open in asks["result"]["output"].as_array().expect("asks array") {
                        let yes = json!({
                            "ask": open["ask"],
                            "reply": "ApproveOnce",
                            "proof": "ConfirmByHand",
                            "effect": open["effect"],
                        });
                        ask(
                            door,
                            "call",
                            &json!({"verb": "checkin.answer", "args": yes}),
                        )
                        .expect("confirm");
                    }
                }
                _ => panic!("{verb}: {answer}"),
            }
        }
        panic!("{verb}: never done");
    }

    #[test]
    fn peer_target_parses_network_wss_and_unix_addresses() {
        assert_eq!(
            PeerTarget::parse("127.0.0.1:9000").unwrap(),
            PeerTarget::Network(NetworkPeer {
                connect: "127.0.0.1:9000".into(),
                host: "127.0.0.1".into(),
                uri: "wss://127.0.0.1:9000/door".into(),
                allow_outer_tls: false,
            })
        );
        assert_eq!(
            PeerTarget::parse("[::1]:9000").unwrap(),
            PeerTarget::Network(NetworkPeer {
                connect: "[::1]:9000".into(),
                host: "::1".into(),
                uri: "wss://[::1]:9000/door".into(),
                allow_outer_tls: false,
            })
        );
        assert_eq!(
            PeerTarget::parse("box.example.com:9443").unwrap(),
            PeerTarget::Network(NetworkPeer {
                connect: "box.example.com:9443".into(),
                host: "box.example.com".into(),
                uri: "wss://box.example.com:9443/door".into(),
                allow_outer_tls: false,
            })
        );
        assert_eq!(
            PeerTarget::parse("wss://box.example.com/door").unwrap(),
            PeerTarget::Network(NetworkPeer {
                connect: "box.example.com:443".into(),
                host: "box.example.com".into(),
                uri: "wss://box.example.com/door".into(),
                allow_outer_tls: true,
            })
        );
        assert_eq!(
            PeerTarget::parse("wss://[::1]:8443/custom").unwrap(),
            PeerTarget::Network(NetworkPeer {
                connect: "[::1]:8443".into(),
                host: "::1".into(),
                uri: "wss://[::1]:8443/custom".into(),
                allow_outer_tls: true,
            })
        );
        assert_eq!(
            PeerTarget::parse("ws://127.0.0.1:9000").unwrap(),
            PeerTarget::Network(NetworkPeer {
                connect: "127.0.0.1:9000".into(),
                host: "127.0.0.1".into(),
                uri: "wss://127.0.0.1:9000/door".into(),
                allow_outer_tls: false,
            })
        );
        assert_eq!(
            PeerTarget::parse("/tmp/door.sock").unwrap(),
            PeerTarget::Unix(PathBuf::from("/tmp/door.sock"))
        );
        assert_eq!(
            PeerTarget::parse("./door.sock").unwrap(),
            PeerTarget::Unix(PathBuf::from("./door.sock"))
        );
        assert_eq!(
            PeerTarget::parse("unix:/tmp/other.sock").unwrap(),
            PeerTarget::Unix(PathBuf::from("/tmp/other.sock"))
        );
        assert!(PeerTarget::parse("https://box.example.com/door").is_err());
        assert!(PeerTarget::parse("wss://").is_err());
        assert!(PeerTarget::parse("   ").is_err());
    }

    /// Point 6: `wss://` through an outer WebPKI TLS carrier (TLS as a carrier only, inner seal
    /// row TLS 1.3 RPK + mutual proof run inside it; even the TLS terminator sees no plaintext of
    /// what crosses).
    #[test]
    fn wss_outer_tls_carrier_runs_inner_seal_and_mutual_proof() {
        let ca_key = KeyPair::generate().expect("ca key");
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).expect("ca params");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "peer-carrier-test-ca");
        let root_der = ca_params.self_signed(&ca_key).unwrap().der().to_vec();
        let issuer = CaIssuer::new(ca_params, ca_key);

        let leaf_key = KeyPair::generate().expect("leaf key");
        let leaf_params = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
        let leaf_cert = leaf_params
            .signed_by(&leaf_key, &issuer)
            .unwrap()
            .der()
            .to_vec();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server_cfg = Arc::new(
            ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(leaf_cert)],
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
                )
                .unwrap(),
        );

        let dir_a = tempfile::tempdir().unwrap();
        let path_a = DoorPath::new();
        let mut host_a = Host::open(Opening {
            first_person: "Ann".into(),
            path: SharedPath::new(path_a.clone()),
            ..Opening::on_this_machine(dir_a.path().join("data"), dir_a.path().join("keys"))
        })
        .unwrap();
        host_a.hear_at_door(path_a.given());
        let machine_a = host_a.machine();
        let keys_a = dir_a.path().join("keys");
        let door_a = door_in(&keys_a);

        let door_a_bg = door_a.clone();
        let thread_a = thread::spawn(move || {
            let _ = host_a.serve(&door_a_bg);
        });
        wait_door(&door_a);
        let ws_door_a = read_ws_door(&keys_a).expect("ws-door A");
        let status_a = ask(&door_a, "status", &json!({})).unwrap()["result"].clone();

        // Outer WebPKI TLS terminator proxying raw bytes to A's outside door, recording everything
        // inside the outer TLS tunnel.
        let proxy_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let proxy_stop = Arc::new(AtomicBool::new(false));
        let terminator_saw = Arc::new(Mutex::new(Vec::<u8>::new()));
        let saw_bg = Arc::clone(&terminator_saw);
        let stop_bg = Arc::clone(&proxy_stop);
        let server_cfg_bg = Arc::clone(&server_cfg);
        let proxy_thread = thread::spawn(move || {
            proxy_listener.set_nonblocking(true).unwrap();
            while !stop_bg.load(Ordering::SeqCst) {
                match proxy_listener.accept() {
                    Ok((mut client_tcp, _)) => {
                        let _ = client_tcp.set_nodelay(true);
                        let mut conn = ServerConnection::new(Arc::clone(&server_cfg_bg)).unwrap();
                        let ok = loop {
                            if !conn.is_handshaking() {
                                break true;
                            }
                            match conn.complete_io(&mut client_tcp) {
                                Ok(_) => {}
                                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                                Err(_) => break false,
                            }
                        };
                        if !ok {
                            // Direct RPK probe cleanly failed against X.509 server; accept outer TLS next.
                            continue;
                        }
                        let mut outer_tls = StreamOwned::new(conn, client_tcp);
                        let mut backend = TcpStream::connect(&ws_door_a).unwrap();
                        let _ = backend.set_nodelay(true);
                        let _ = outer_tls.get_ref().set_nonblocking(true);
                        let _ = backend.set_nonblocking(true);
                        let mut buf = [0u8; 4096];
                        while !stop_bg.load(Ordering::SeqCst) {
                            let mut idle = true;
                            match outer_tls.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    idle = false;
                                    saw_bg.lock().unwrap().extend_from_slice(&buf[..n]);
                                    if write_all_nb(&mut backend, &buf[..n], &stop_bg).is_err() {
                                        break;
                                    }
                                }
                                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                                Err(_) => break,
                            }
                            match backend.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    idle = false;
                                    saw_bg.lock().unwrap().extend_from_slice(&buf[..n]);
                                    if write_all_nb(&mut outer_tls, &buf[..n], &stop_bg).is_err() {
                                        break;
                                    }
                                    let _ = flush_nb(&mut outer_tls, &stop_bg);
                                }
                                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                                Err(_) => break,
                            }
                            if idle {
                                thread::sleep(Duration::from_millis(2));
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });

        // Start joining host B pointed at the outer WebPKI TLS carrier via `wss://`.
        let dir_b = tempfile::tempdir().unwrap();
        let path_b = DoorPath::new();
        path_b.given().links.add_outer_tls_root(root_der);
        path_b
            .peer_addr(machine_a, &format!("wss://{proxy_addr}/door"))
            .unwrap();
        let mut host_b = Host::open(Opening {
            start: core_gate::open::Start::Joining,
            path: SharedPath::new(path_b.clone()),
            ..Opening::on_this_machine(dir_b.path().join("data"), dir_b.path().join("keys"))
        })
        .unwrap();
        host_b.hear_at_door(path_b.given());
        host_b.meet(machine_a);
        let door_b = door_in(&dir_b.path().join("keys"));
        let door_b_bg = door_b.clone();
        let thread_b = thread::spawn(move || {
            let _ = host_b.serve(&door_b_bg);
        });
        wait_door(&door_b);

        // Pair B to A through the doors.
        let link = ask(
            &door_a,
            "call",
            &json!({
                "verb": "machine.show_link",
                "args": {
                    "reach": "Vault",
                    "answer": {"owner": status_a["first_person"], "class": "Yours"},
                    "temporary": null
                },
                "call": fresh_name(),
            }),
        )
        .unwrap();
        let answer = ask(
            &door_b,
            "answer_pairing",
            &json!({"offer_raw": link["result"]["output_raw"]}),
        )
        .unwrap();
        let redeem = ask(
            &door_a,
            "call",
            &json!({
                "verb": "machine.redeem",
                "args_raw": answer["result"]["output_raw"],
                "call": fresh_name(),
            }),
        )
        .unwrap();
        assert_eq!(redeem["result"]["answer"], json!("done"), "{redeem}");

        // Wait for B to join through the outer WebPKI TLS carrier.
        let start = Instant::now();
        loop {
            let st = ask(&door_b, "status", &json!({})).unwrap()["result"].clone();
            if st["joined"] == json!(true) && st["rooted"] == json!(true) {
                break;
            }
            assert!(start.elapsed() < WAIT, "B never joined over wss:// carrier");
            thread::sleep(Duration::from_millis(10));
        }

        let owner_key = crate::door::OwnKey::make(&dir_a.path().join("owner_key")).unwrap();
        let vault_id = serde_json::from_value(status_a["vault"].clone()).unwrap();
        let owner_person = serde_json::from_value(status_a["first_person"].clone()).unwrap();
        owner_act(
            &door_a,
            "people.enrol_key",
            json!(owner_key.enrol_args(vault_id, owner_person)),
        );
        let marker = "outer-tls-carrier-inner-seal-marker-551923";
        let invited = owner_act(
            &door_a,
            "people.invite",
            json!({
                "kind": "Human",
                "label": marker,
                "lasts": 86_400_000,
                "by_link": false,
                "asks_account": false,
            }),
        );
        owner_act(
            &door_a,
            "people.accept",
            json!({"invitation": invited["invitation"]}),
        );
        let start = Instant::now();
        loop {
            let (found, _) = crate::door::call_as(
                &door_b,
                &owner_key,
                &json!({"verb": "people.read", "args": null}).to_string(),
            )
            .unwrap();
            if found.to_string().contains(marker) {
                break;
            }
            assert!(
                start.elapsed() < WAIT,
                "marker never crossed wss:// carrier"
            );
            thread::sleep(Duration::from_millis(10));
        }

        // Even INSIDE the outer TLS carrier (after outer TLS was stripped by the proxy), the inner
        // TLS 1.3 RPK seal hides every byte of the marker.
        let inside_outer = terminator_saw.lock().unwrap().clone();
        assert!(
            !inside_outer.is_empty(),
            "outer TLS terminator forwarded bytes"
        );
        assert!(
            !inside_outer
                .windows(marker.len())
                .any(|w| w == marker.as_bytes()),
            "outer TLS carrier saw plaintext marker inside outer TLS"
        );

        let _ = ask(&door_b, "stop", &json!({}));
        let _ = ask(&door_a, "stop", &json!({}));
        proxy_stop.store(true, Ordering::SeqCst);
        let _ = thread_b.join();
        let _ = thread_a.join();
        let _ = proxy_thread.join();
    }

    fn write_all_nb(w: &mut impl Write, mut data: &[u8], stop: &AtomicBool) -> io::Result<()> {
        while !data.is_empty() && !stop.load(Ordering::SeqCst) {
            match w.write(data) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "eof")),
                Ok(n) => data = &data[n..],
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn flush_nb(w: &mut impl Write, stop: &AtomicBool) -> io::Result<()> {
        while !stop.load(Ordering::SeqCst) {
            match w.flush() {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Law L1/L2/L3 boundary: an unsealed plain-TCP peer-link attempt is refused with
    /// `host.ws_peer_seal_required`, and a machine that was paired and then removed from the vault
    /// is refused with `gate.machine_not_standing`.
    #[test]
    fn unsealed_peer_link_and_removed_machine_are_refused() {
        let dir_a = tempfile::tempdir().unwrap();
        let path_a = DoorPath::new();
        let mut host_a = Host::open(Opening {
            first_person: "Ann".into(),
            path: SharedPath::new(path_a.clone()),
            ..Opening::on_this_machine(dir_a.path().join("data"), dir_a.path().join("keys"))
        })
        .unwrap();
        host_a.hear_at_door(path_a.given());
        let machine_a = host_a.machine();
        let keys_a = dir_a.path().join("keys");
        let door_a = door_in(&keys_a);

        let door_a_bg = door_a.clone();
        let thread_a = thread::spawn(move || {
            let _ = host_a.serve(&door_a_bg);
        });
        wait_door(&door_a);
        let ws_door_a = read_ws_door(&keys_a).unwrap();
        let status_a = ask(&door_a, "status", &json!({})).unwrap()["result"].clone();

        // Make a joining host B, answer A's pairing link, redeem it on A.
        let dir_b = tempfile::tempdir().unwrap();
        let mut host_b = Host::open(Opening {
            start: core_gate::open::Start::Joining,
            ..Opening::on_this_machine(dir_b.path().join("data"), dir_b.path().join("keys"))
        })
        .unwrap();
        let link = ask(
            &door_a,
            "call",
            &json!({
                "verb": "machine.show_link",
                "args": {
                    "reach": "Vault",
                    "answer": {"owner": status_a["first_person"], "class": "Yours"},
                    "temporary": null
                },
                "call": fresh_name(),
            }),
        )
        .unwrap();
        let offer_bytes =
            hex::decode_vec_any_case(link["result"]["output_raw"].as_str().expect("offer_raw"))
                .unwrap();
        let offer: core_machine::pairing::ChallengeBoundPin =
            postcard::from_bytes(&offer_bytes).unwrap();
        let answer = host_b.answer_pairing(&offer).unwrap();
        let b_signer = host_b.gate().ws_door_signer().expect("B ws door signer");
        let b_id = host_b.machine();
        let answer_raw = hex::encode(&postcard::to_allocvec(&answer).unwrap());
        let redeem = ask(
            &door_a,
            "call",
            &json!({
                "verb": "machine.redeem",
                "args_raw": answer_raw,
                "call": fresh_name(),
            }),
        )
        .unwrap();
        assert_eq!(redeem["result"]["answer"], json!("done"), "{redeem}");

        // 1. Plain (unsealed) loopback TCP peer-link upgrade is refused with WS_PEER_SEAL_REQUIRED.
        let mut plain = TcpStream::connect(&ws_door_a).unwrap();
        plain.set_read_timeout(Some(WAIT)).unwrap();
        plain.set_write_timeout(Some(WAIT)).unwrap();
        let mut challenge_line = Vec::new();
        io::BufReader::new(&mut plain)
            .read_until(b'\n', &mut challenge_line)
            .unwrap();
        assert!(challenge_line.ends_with(b"\n"));
        let dummy_proof = PeerLinkProof {
            version: 1,
            machine: b_id,
            key: b_signer.public(),
            signature: b_signer.sign(b"not-a-channel-binding"),
        };
        let mut req = format!("ws://{ws_door_a}/door")
            .into_client_request()
            .unwrap();
        req.headers_mut().insert(
            PEER_PROOF_HEADER,
            hex::encode(&serde_json::to_vec(&dummy_proof).unwrap())
                .parse()
                .unwrap(),
        );
        let plain_err = tungstenite::client(req, plain).unwrap_err();
        match plain_err {
            tungstenite::HandshakeError::Failure(WsError::Http(resp)) => {
                assert_eq!(resp.status(), tungstenite::http::StatusCode::UNAUTHORIZED);
                assert_eq!(
                    resp.headers()
                        .get(host_door_client::REFUSAL_HEADER)
                        .and_then(|v| v.to_str().ok()),
                    Some(WS_PEER_SEAL_REQUIRED)
                );
            }
            other => panic!("expected HTTP 401 with {WS_PEER_SEAL_REQUIRED}, got {other:?}"),
        }

        // 2. Remove B from A's vault, then have B dial A over sealed TLS 1.3 -> refused with
        //    `gate.machine_not_standing`.
        owner_act(&door_a, "machine.remove", json!({"machine": b_id}));
        let (tls, binding) = SealedStream::connect_tcp(&ws_door_a, Some(WAIT)).unwrap();
        let err = match connect_peer_stream(
            tls,
            binding,
            &format!("wss://{ws_door_a}/door"),
            machine_a,
            &b_signer,
        ) {
            Err(err) => err,
            Ok(_) => panic!("removed machine must not connect"),
        };
        assert_eq!(
            refusal_word(&err),
            Some(core_gate::judge::words::MACHINE_NOT_STANDING.as_str()),
            "removed machine must be refused with gate.machine_not_standing, got: {err}"
        );

        let _ = ask(&door_a, "stop", &json!({}));
        let _ = thread_a.join();
    }
}
