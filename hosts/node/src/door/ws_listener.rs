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
use super::{Asked, Reply, What, bind, ws_rpc};
use crate::ws::upgrade::{AuthDenied, UpgradeRequest};
use crate::ws::{self, Limits, Socket};
use core_base::register::Refusal;
use core_gate::call::BoundKey;
use core_gate::types::CallId;
use core_people::{Challenge, Presented};
use host_door_client::{Caller, INVITE_PROOF_HEADER, InviteeProof, fresh_bytes, ws_door_in};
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

/// Header carrying the caller's hex-encoded JSON [`Caller`] proof over the upgrade challenge.
const PROOF_HEADER: &str = "X-Oneiron-Proof";

/// Bound for completing challenge + HTTP upgrade + `hello` on one incoming connection.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Brief initial peek before writing the pre-HTTP challenge line: a raw HTTP/WebSocket client that
/// speaks immediately without waiting for a challenge receives a clean HTTP 401 with no prefix.
const CLIENT_FIRST_WAIT: Duration = Duration::from_millis(50);

/// Counter for unique temporary file names when atomically publishing `<keys>/ws-door`.
static ADDR_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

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
        reply: mpsc::Sender<Result<AdmittedInvitee, Refusal>>,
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
    ) -> Result<AdmittedInvitee, AuthDenied> {
        let (reply, rx) = mpsc::channel();
        self.submit(WsAuth::BindInvitee { call, proof, reply })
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
    Tcp(TcpListener),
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
                let bound = listener.local_addr()?.to_string();
                listener.set_nonblocking(true)?;
                Ok((Self::Tcp(listener), bound))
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
            Self::Tcp(listener) => listener.as_raw_fd(),
            Self::Unix { listener, .. } => listener.as_raw_fd(),
        }
    }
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
    ) -> Self {
        Self {
            addr_file: owner_door.parent().map(ws_door_in),
            route,
            auth: WsAuthClient { send, waiting },
            configured: None,
            bound: None,
            acceptor: None,
            active: Arc::new(ActiveConns::default()),
        }
    }

    pub(super) fn initialized(&self) -> bool {
        self.configured.is_some()
    }

    pub(super) fn bound(&self) -> Option<&str> {
        self.bound.as_deref()
    }

    /// Reconciles the live listener against `configured` (the current `machine.ws_listen` value).
    /// A failed bind is logged to stderr and leaves the host and its other doors serving.
    pub(super) fn reconcile(&mut self, configured: &str) {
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
        let active = Arc::clone(&self.active);
        let thread = thread::spawn(move || {
            accept_loop(listener, wake, stop_thread, auth, route, active);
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

fn accept_loop(
    listener: RawListener,
    mut wake: UnixStream,
    stop: Arc<AtomicBool>,
    auth: WsAuthClient,
    route: ws_rpc::Route,
    active: Arc<ActiveConns>,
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
            RawListener::Tcp(tcp) => loop {
                match tcp.accept() {
                    Ok((stream, peer)) => {
                        if stream.set_nonblocking(false).is_err() {
                            continue;
                        }
                        let (auth, route, active) =
                            (auth.clone(), route.clone(), Arc::clone(&active));
                        thread::spawn(move || {
                            handle_connection(stream, peer, auth, route, active);
                        });
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            },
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
                            handle_connection(stream, peer, auth, route, active);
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

trait WsStream: Socket + Send + 'static {
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()>;
    fn shutdown_handle(&self) -> io::Result<ShutdownHandle>;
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

impl WsStream for UnixStream {
    fn set_timeouts(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(timeout)?;
        self.set_write_timeout(timeout)
    }

    fn shutdown_handle(&self) -> io::Result<ShutdownHandle> {
        self.try_clone().map(ShutdownHandle::Unix)
    }
}

fn handle_connection<S: WsStream>(
    mut stream: S,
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

    let admitted = ws::upgrade::accept(stream, peer, Limits::default(), |req| {
        verify_upgrade_request(req, call, &mut challenge_guard, &auth)
    });
    let Ok(admitted) = admitted else {
        return;
    };
    let (mut wire, actor) = admitted.into_parts();
    if wire.handshake_hello().is_err() {
        return;
    }
    if wire.stream().set_timeouts(None).is_err() {
        return;
    }
    match actor {
        DoorActor::Bound(bound_key) => {
            let _ = route.serve(wire, bound_key);
        }
        DoorActor::Invitee(admitted_invitee) => {
            let _ = route.serve_invitee(wire, admitted_invitee);
        }
    }
}

enum DoorActor {
    Bound(BoundKey),
    Invitee(AdmittedInvitee),
}

fn verify_upgrade_request(
    req: UpgradeRequest<'_>,
    call: CallId,
    challenge_guard: &mut ChallengeGuard<'_>,
    auth: &WsAuthClient,
) -> Result<DoorActor, AuthDenied> {
    let has_standing = req.request().headers().contains_key(PROOF_HEADER);
    let has_invitee = req.request().headers().contains_key(INVITE_PROOF_HEADER);
    if has_standing && has_invitee {
        return Err(AuthDenied::new("conflicting proof headers"));
    }
    if has_invitee {
        let proof = decode_invite_proof_header(req)?;
        challenge_guard.disarm();
        auth.bind_invitee(call, proof).map(DoorActor::Invitee)
    } else {
        let presented = decode_proof_header(req)?;
        challenge_guard.disarm();
        auth.bind(call, presented).map(DoorActor::Bound)
    }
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

fn decode_proof_header(req: UpgradeRequest<'_>) -> Result<Presented, AuthDenied> {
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
    Ok(Presented::Key {
        key: caller.key,
        signature: caller.signature,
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
}
