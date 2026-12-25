//! Pre-upgrade WebSocket admission boundary.
//!
//! Accepts an RFC 6455 upgrade on a caller-supplied synchronous stream only after the host verifier
//! ([`HostVerifier`]) verifies the caller. A caller that proves its key is admitted from any peer
//! address, whatever its `Origin` header. No local address is implicitly trusted: every unproved
//! upgrade (loopback included) receives HTTP 401 before switching protocols, never a WebSocket or
//! dispatch.
//!
//! Its sole output is [`Admitted`], whose private fields guarantee that only a verified upgrade
//! can construct one.

use super::write::socket_error;
use super::{Frame, Limits, Wire};
use crate::Host;
use core_base::register::{Name, Refusal};
use core_gate::call::BoundKey;
use core_gate::types::CallId;
use core_people::Presented;
use std::error::Error;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use tungstenite::handshake::machine::{HandshakeMachine, RoundResult, StageResult};
use tungstenite::handshake::server::{Request, create_response, write_response};
use tungstenite::http::{Response as HttpResponse, StatusCode};
use tungstenite::protocol::WebSocketConfig;

/// One admitted WebSocket paired with the one verified identity that opened it.
///
/// Both fields are private to `ws::upgrade`, so the only route to an `Admitted` value is a
/// verified [`accept`] or [`accept_with`]. No client-chosen connection identifier is carried.
pub struct Admitted<S, A = BoundKey> {
    wire: Wire<S>,
    actor: A,
}

impl<S, A> Admitted<S, A> {
    /// The verified identity returned by the host authenticator at upgrade time.
    pub fn actor(&self) -> &A {
        &self.actor
    }

    /// Borrows the admitted wire.
    pub fn wire(&self) -> &Wire<S> {
        &self.wire
    }

    /// Mutably borrows the admitted wire.
    pub fn wire_mut(&mut self) -> &mut Wire<S> {
        &mut self.wire
    }

    /// Splits this admitted connection into its wire and verified identity.
    pub fn into_parts(self) -> (Wire<S>, A) {
        (self.wire, self.actor)
    }
}

impl<S: Read + Write, A> Admitted<S, A> {
    /// Serves calls on this admitted connection, forwarding the upgrade-verified identity
    /// alongside each call frame to the host-supplied route callback.
    pub fn pump(
        &mut self,
        mut route: impl FnMut(&A, &Frame) -> io::Result<Vec<u8>>,
    ) -> io::Result<()> {
        let actor = &self.actor;
        self.wire.pump(|call| route(actor, call))
    }
}

/// Pre-upgrade HTTP request paired with the host-supplied trusted peer address.
///
/// The adapter imposes no Origin allowlist or peer IP allowlist; the host verifier inspects this
/// request and returns the verified identity or an [`AuthDenied`].
#[derive(Clone, Copy, Debug)]
pub struct UpgradeRequest<'a> {
    request: &'a Request,
    peer: SocketAddr,
}

impl<'a> UpgradeRequest<'a> {
    /// The parsed RFC 6455 HTTP/1.1 upgrade request.
    pub fn request(&self) -> &'a Request {
        self.request
    }

    /// The trusted peer address supplied by the host, never read from HTTP headers.
    pub fn peer(&self) -> SocketAddr {
        self.peer
    }
}

/// Authentication refusal returned by a host verifier.
///
/// The reason is retained for host-side diagnostics only; the HTTP 401 wire response never
/// reflects credentials, secrets, or internal refusal text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthDenied {
    reason: String,
    refusal_word: Option<Name>,
}

impl AuthDenied {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            refusal_word: None,
        }
    }

    /// Constructs a refusal carrying a canonical registered refusal word (`Name`) to surface on
    /// `X-Oneiron-Refusal` (used only for invitee upgrade attempts; never reflects free-form text
    /// or secrets).
    pub fn with_refusal_word(refusal: Refusal) -> Self {
        Self {
            reason: refusal.to_string(),
            refusal_word: Some(refusal.word),
        }
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn refusal_word(&self) -> Option<&Name> {
        self.refusal_word.as_ref()
    }
}

impl fmt::Display for AuthDenied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl Error for AuthDenied {}

impl From<Refusal> for AuthDenied {
    fn from(refusal: Refusal) -> Self {
        Self::new(refusal.to_string())
    }
}

/// Host-supplied authenticator run before HTTP `101 Switching Protocols`.
///
/// Consumes `self` so verification runs at most once per upgrade attempt. Returning `Ok(actor)`
/// admits the connection under that verified identity; returning `Err(_)` refuses the upgrade
/// with HTTP 401 before switching protocols.
pub trait HostVerifier {
    type Actor;

    fn verify(self, request: UpgradeRequest<'_>) -> Result<Self::Actor, AuthDenied>;
}

impl<F, A> HostVerifier for F
where
    F: FnOnce(UpgradeRequest<'_>) -> Result<A, AuthDenied>,
{
    type Actor = A;

    fn verify(self, request: UpgradeRequest<'_>) -> Result<Self::Actor, AuthDenied> {
        self(request)
    }
}

/// Why a WebSocket upgrade did not produce an [`Admitted`] connection.
#[derive(Debug)]
pub enum UpgradeError {
    /// The host verifier refused authentication; HTTP 401 was sent before switching protocols.
    Unauthorized(AuthDenied),
    /// The stream did not complete a valid RFC 6455 HTTP upgrade or failed during I/O.
    Handshake(io::Error),
}

impl fmt::Display for UpgradeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized(denied) => write!(f, "WebSocket upgrade unauthorized: {denied}"),
            Self::Handshake(error) => write!(f, "WebSocket upgrade failed: {error}"),
        }
    }
}

impl Error for UpgradeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Unauthorized(denied) => Some(denied),
            Self::Handshake(error) => Some(error),
        }
    }
}

/// Runs the pre-upgrade admission boundary on a supplied synchronous stream with a [`HostVerifier`].
pub fn accept_with<S, V>(
    stream: S,
    peer: SocketAddr,
    limits: Limits,
    verifier: V,
) -> Result<Admitted<S, V::Actor>, UpgradeError>
where
    S: Read + Write,
    V: HostVerifier,
{
    accept(stream, peer, limits, |req| verifier.verify(req))
}

/// Runs the pre-upgrade admission boundary on a supplied synchronous stream.
///
/// Invokes `verifier` before writing HTTP `101 Switching Protocols`, with no local-address
/// exemption, no peer IP allowlist, and no Origin allowlist. A caller whose proof verifies is
/// admitted from any address regardless of `Origin`; every unverified upgrade receives HTTP 401
/// and never produces a WebSocket or [`Admitted`]. Any post-upgrade frame bytes pipelined after
/// the HTTP upgrade request are preserved in the admitted [`Wire`].
pub fn accept<S, A, F>(
    stream: S,
    peer: SocketAddr,
    limits: Limits,
    verifier: F,
) -> Result<Admitted<S, A>, UpgradeError>
where
    S: Read + Write,
    F: FnOnce(UpgradeRequest<'_>) -> Result<A, AuthDenied>,
{
    let config = WebSocketConfig::default()
        .max_frame_size(limits.decoded)
        .max_message_size(limits.decoded);
    let (stream, request, tail) = read_upgrade_request(stream)?;
    let response =
        create_response(&request).map_err(|error| UpgradeError::Handshake(socket_error(error)))?;

    let context = UpgradeRequest {
        request: &request,
        peer,
    };
    let actor = match verifier(context) {
        Ok(actor) => actor,
        Err(denied) => {
            let _ = write_http_refusal(
                stream,
                StatusCode::UNAUTHORIZED,
                denied.refusal_word().map(Name::as_str),
                None,
            );
            return Err(UpgradeError::Unauthorized(denied));
        }
    };

    let mut output = Vec::new();
    write_response(&mut output, &response)
        .map_err(|error| UpgradeError::Handshake(socket_error(error)))?;
    let stream = write_handshake_response(stream, &output)?;

    Ok(Admitted {
        wire: Wire::from_buffered(stream, config, tail, limits, Vec::new()),
        actor,
    })
}

fn read_upgrade_request<S: Read + Write>(stream: S) -> Result<(S, Request, Vec<u8>), UpgradeError> {
    let mut machine = HandshakeMachine::start_read(stream);
    loop {
        match machine.single_round::<Request>() {
            Ok(RoundResult::Incomplete(next)) => machine = next,
            Ok(RoundResult::WouldBlock(_)) => {
                return Err(UpgradeError::Handshake(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "WebSocket upgrade would block",
                )));
            }
            Ok(RoundResult::StageFinished(StageResult::DoneReading {
                stream,
                result,
                tail,
            })) => return Ok((stream, result, tail)),
            Ok(RoundResult::StageFinished(StageResult::DoneWriting(_))) => {
                unreachable!("read stage never finishes as write")
            }
            Err(error) => return Err(UpgradeError::Handshake(socket_error(error))),
        }
    }
}

fn write_handshake_response<S: Write>(mut stream: S, response: &[u8]) -> Result<S, UpgradeError> {
    stream
        .write_all(response)
        .map_err(UpgradeError::Handshake)?;
    stream.flush().map_err(UpgradeError::Handshake)?;
    Ok(stream)
}

/// Spends one challenge previously issued by [`Host::challenge`] from `host.asked` and binds
/// the caller's proved key in the Gate ([`core_gate::Gate::bind_key`]).
///
/// The challenge is removed on the first attempt and is never fabricated from the current clock
/// when missing, so replaying a proof or reconnecting without proving a fresh challenge fails.
pub fn bind_connection_key(
    host: &mut Host,
    call: CallId,
    presented: &Presented,
) -> Result<BoundKey, Refusal> {
    let Some(asked) = host.asked.remove(&call) else {
        return Err(Refusal::new(
            core_people::words::BAD_PROOF,
            "the upgrade challenge was not issued by this host or was already spent",
        ));
    };
    host.gate.bind_key(call, presented, asked)
}

/// Encodes one complete HTTP/1.1 pre-upgrade refusal response (4xx or 5xx): validated status line,
/// headers with no leading space, `\r\n\r\n` terminator, and `Content-Length` computed strictly
/// from the body's byte length.
pub(crate) fn encode_http_refusal(
    status: StatusCode,
    refusal_word: Option<&str>,
    body: Option<&str>,
) -> io::Result<Vec<u8>> {
    if !status.is_client_error() && !status.is_server_error() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("pre-upgrade refusal status must be 4xx or 5xx, got {status}"),
        ));
    }
    let body_bytes = body.map(str::as_bytes).unwrap_or(&[]);
    let mut builder = HttpResponse::builder()
        .status(status)
        .header("Connection", "close")
        .header("Cache-Control", "no-store")
        .header("Content-Length", body_bytes.len().to_string());
    if !body_bytes.is_empty() {
        builder = builder.header("Content-Type", "text/plain; charset=utf-8");
    }
    if let Some(word) = refusal_word {
        builder = builder.header(host_door_client::REFUSAL_HEADER, word);
    }
    let response = builder
        .body(())
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
    let mut output = Vec::with_capacity(256 + body_bytes.len());
    write_response(&mut output, &response).map_err(socket_error)?;
    output.extend_from_slice(body_bytes);
    Ok(output)
}

/// The single writer for every pre-upgrade HTTP/1.1 refusal answer (4xx/5xx) emitted by the
/// outside door before switching protocols.
pub fn write_http_refusal<S: Write>(
    mut stream: S,
    status: StatusCode,
    refusal_word: Option<&str>,
    body: Option<&str>,
) -> io::Result<S> {
    let bytes = encode_http_refusal(status, refusal_word, body)?;
    stream.write_all(&bytes)?;
    stream.flush()?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Opening;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use core_base::hex;
    use core_gate::core_body::part_a::setting as setting_verbs;
    use core_gate::core_body::part_b::vault as vault_verbs;
    use core_gate::types::{CallAnswer, CallReq, Clock, Times};
    use core_pack_api::ActInput;
    use core_people::proof::PURPOSE_CALLER_PROOF;
    use core_rows::scope::Moment;
    use core_secret::Keystore;
    use host_door_client::Caller;
    use host_door_client::ws::Frame as ClientFrame;
    use proptest::prelude::*;
    use std::io::{Cursor, Read, Write};
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
    use std::num::NonZeroUsize;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;
    use tungstenite::client::IntoClientRequest;
    use tungstenite::handshake::HandshakeError;
    use tungstenite::protocol::Role;
    use tungstenite::{Error as WsError, Message, WebSocket, client};

    const TEST_PROOF_HEADER: &str = "X-Test-Proof";

    struct StepClock(AtomicU64);

    impl StepClock {
        fn new(start_ms: u64) -> Self {
            Self(AtomicU64::new(start_ms))
        }
    }

    impl Clock for StepClock {
        fn now(&self) -> Times {
            let ms = self.0.fetch_add(10, Ordering::SeqCst);
            Times {
                recording: Moment(ms),
                authority: Moment(ms),
            }
        }
    }

    struct HostKeyVerifier<'a> {
        host: &'a mut Host,
        call: CallId,
    }

    impl HostVerifier for HostKeyVerifier<'_> {
        type Actor = BoundKey;

        fn verify(self, request: UpgradeRequest<'_>) -> Result<Self::Actor, AuthDenied> {
            let presented = decode_proof_header(request)?;
            bind_connection_key(self.host, self.call, &presented).map_err(AuthDenied::from)
        }
    }

    struct MemoryStream {
        incoming: Cursor<Vec<u8>>,
        outgoing: Arc<std::sync::Mutex<Vec<u8>>>,
    }

    impl MemoryStream {
        fn new(incoming: Vec<u8>) -> (Self, Arc<std::sync::Mutex<Vec<u8>>>) {
            let outgoing = Arc::new(std::sync::Mutex::new(Vec::new()));
            let stream = Self {
                incoming: Cursor::new(incoming),
                outgoing: Arc::clone(&outgoing),
            };
            (stream, outgoing)
        }
    }

    impl Read for MemoryStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.incoming.read(buf)
        }
    }

    impl Write for MemoryStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.outgoing.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn limits(decoded: Option<usize>) -> Limits {
        Limits {
            decoded,
            threshold: 16 * 1024,
            chunk: NonZeroUsize::new(64).unwrap(),
        }
    }

    fn open_host(dir: &tempfile::TempDir) -> Host {
        let opening = Opening {
            first_person: "Owner".into(),
            clock: Arc::new(StepClock::new(10_000)),
            ..Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"))
        };
        Host::open(opening).expect("host opens")
    }

    fn loopback_pair() -> (TcpStream, TcpStream, SocketAddr) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("loopback listener");
        let addr = listener.local_addr().expect("listener addr");
        let client_stream = TcpStream::connect(addr).expect("loopback connect");
        let (server_stream, peer) = listener.accept().expect("loopback accept");
        for stream in [&client_stream, &server_stream] {
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("read timeout");
            stream
                .set_write_timeout(Some(Duration::from_secs(10)))
                .expect("write timeout");
        }
        (client_stream, server_stream, peer)
    }

    fn encode_proof(presented: &Presented) -> String {
        let Presented::Key { key, signature } = presented else {
            panic!("test helper encodes Presented::Key only");
        };
        let caller = Caller {
            key: *key,
            signature: signature.clone(),
            second: None,
        };
        hex::encode(&serde_json::to_vec(&caller).expect("caller encodes"))
    }

    fn decode_proof_header(request: UpgradeRequest<'_>) -> Result<Presented, AuthDenied> {
        let raw = request
            .request()
            .headers()
            .get(TEST_PROOF_HEADER)
            .ok_or_else(|| AuthDenied::new("missing proof"))?
            .to_str()
            .map_err(|_| AuthDenied::new("non-ascii proof"))?;
        let bytes = hex::decode_vec(raw).ok_or_else(|| AuthDenied::new("bad hex proof"))?;
        let caller: Caller =
            serde_json::from_slice(&bytes).map_err(|_| AuthDenied::new("malformed caller"))?;
        if caller.second.is_some() {
            return Err(AuthDenied::new("kit proof not accepted for key binding"));
        }
        Ok(Presented::Key {
            key: caller.key,
            signature: caller.signature,
        })
    }

    fn sign_for_host_challenge(host: &mut Host, call: CallId) -> Presented {
        let challenge = host.challenge(call);
        let asked = host.asked[&call];
        let presented = host
            .gate
            .present_signing_key(call, asked)
            .expect("owner signing key signs challenge");
        let Presented::Key { key, signature } = &presented else {
            panic!("expected key proof");
        };
        assert!(core_secret::verify(
            key,
            PURPOSE_CALLER_PROOF,
            &challenge.message(),
            signature,
        ));
        presented
    }

    fn raw_upgrade_request(extra_headers: &str) -> String {
        let nonce = STANDARD.encode(b"the sample nonce");
        format!(
            "GET /door HTTP/1.1\r\n\
             Host: 127.0.0.1\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {nonce}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             {extra_headers}\
             \r\n"
        )
    }

    fn read_to_eof(stream: &mut TcpStream) -> String {
        let mut response = Vec::new();
        stream.read_to_end(&mut response).expect("read response");
        String::from_utf8(response).expect("utf-8 HTTP response")
    }

    #[test]
    fn ws_server_refuse_unverified_upgrade_public() {
        // 1. Raw proper RFC 6455 upgrade over a Linux loopback pair without accepted
        // authentication (even carrying a client-chosen connection id and forwarded header):
        // must observe HTTP 401 before switching protocols, never a WebSocket or dispatch.
        {
            let (mut client_stream, server_stream, peer) = loopback_pair();
            assert!(peer.ip().is_loopback());
            let dispatched = Arc::new(AtomicUsize::new(0));
            let dispatched_server = Arc::clone(&dispatched);

            let server = thread::spawn(move || {
                let result = accept(
                    server_stream,
                    peer,
                    Limits::default(),
                    |_req| -> Result<BoundKey, AuthDenied> {
                        Err(AuthDenied::new("missing authentication"))
                    },
                );
                match result {
                    Ok(mut admitted) => {
                        let _ = admitted.pump(|_, _| {
                            dispatched_server.fetch_add(1, Ordering::SeqCst);
                            Ok(Vec::new())
                        });
                        true
                    }
                    Err(UpgradeError::Unauthorized(_)) => false,
                    Err(other) => panic!("expected Unauthorized, got: {other:?}"),
                }
            });

            let request = raw_upgrade_request(
                "X-Connection-Id: client-claimed-owner\r\nX-Forwarded-For: 127.0.0.1\r\n",
            );
            client_stream
                .write_all(request.as_bytes())
                .expect("write upgrade");
            client_stream.flush().expect("flush upgrade");

            let raw = read_to_eof(&mut client_stream);
            let lower = raw.to_ascii_lowercase();
            assert!(
                raw.starts_with("HTTP/1.1 401 "),
                "expected HTTP 401 before protocol switch, got: {raw:?}"
            );
            assert!(!raw.contains("101"), "must never switch protocols: {raw:?}");
            assert!(
                !lower.contains("sec-websocket-accept"),
                "must never emit Sec-WebSocket-Accept on 401: {raw:?}"
            );
            assert!(
                !lower.contains("\r\nupgrade:"),
                "must never emit Upgrade header on 401: {raw:?}"
            );
            assert!(!server.join().expect("server thread"), "must not admit");
            assert_eq!(dispatched.load(Ordering::SeqCst), 0);
        }

        // 2. Real tungstenite RFC 6455 client over a Linux loopback pair against a real Host
        // verifier without authentication: observes HTTP 401, never obtains a WebSocket or runs
        // dispatch.
        {
            let dir = tempfile::tempdir().expect("tempdir");
            let mut host = open_host(&dir);
            let challenge_call = CallId::of(&[b"ws-unauth-loopback"]);
            let _issued = host.challenge(challenge_call);
            let (client_stream, server_stream, peer) = loopback_pair();
            let dispatched = Arc::new(AtomicUsize::new(0));
            let dispatched_server = Arc::clone(&dispatched);

            let server = thread::spawn(move || {
                let outcome = accept_with(
                    server_stream,
                    peer,
                    Limits::default(),
                    HostKeyVerifier {
                        host: &mut host,
                        call: challenge_call,
                    },
                );
                match outcome {
                    Ok(mut admitted) => {
                        let _ = admitted.pump(|_, _| {
                            dispatched_server.fetch_add(1, Ordering::SeqCst);
                            Ok(Vec::new())
                        });
                        panic!("unauthenticated upgrade must never reach dispatch");
                    }
                    Err(UpgradeError::Unauthorized(_)) => {}
                    Err(other) => panic!("expected Unauthorized, got: {other:?}"),
                }
            });

            let err = client("ws://127.0.0.1/door", client_stream)
                .expect_err("unauthenticated loopback upgrade must fail");
            match err {
                HandshakeError::Failure(WsError::Http(resp)) => {
                    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                    assert!(!resp.headers().contains_key("sec-websocket-accept"));
                    assert!(!resp.headers().contains_key("upgrade"));
                }
                other => panic!("expected HTTP 401 failure, got: {other:?}"),
            }
            server.join().expect("server thread");
            assert_eq!(dispatched.load(Ordering::SeqCst), 0);
        }

        // 3. IPv6 loopback [::1] also gets no local-address trust when available on this kernel.
        if let Ok(listener) = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)) {
            let addr = listener.local_addr().expect("v6 addr");
            let mut client_stream = TcpStream::connect(addr).expect("v6 connect");
            let (server_stream, peer) = listener.accept().expect("v6 accept");
            let server = thread::spawn(move || {
                let outcome = accept(
                    server_stream,
                    peer,
                    Limits::default(),
                    |_req| -> Result<BoundKey, AuthDenied> {
                        Err(AuthDenied::new("unverified v6 loopback"))
                    },
                );
                assert!(matches!(outcome, Err(UpgradeError::Unauthorized(_))));
            });
            client_stream
                .write_all(raw_upgrade_request("").as_bytes())
                .expect("write v6 upgrade");
            let raw = read_to_eof(&mut client_stream);
            assert!(raw.starts_with("HTTP/1.1 401 "), "got: {raw:?}");
            server.join().expect("v6 server thread");
        }

        // 4. IPv4-mapped IPv6 loopback (::ffff:127.0.0.1) and remote peers also get HTTP 401 when
        // unverified.
        for peer in [
            SocketAddr::new(IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped()), 50_002),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)), 50_003),
        ] {
            let (mut client_stream, server_stream, _) = loopback_pair();
            let server = thread::spawn(move || {
                let outcome = accept(server_stream, peer, Limits::default(), |_req| {
                    Err::<BoundKey, _>(AuthDenied::new("unverified peer"))
                });
                assert!(matches!(outcome, Err(UpgradeError::Unauthorized(_))));
            });
            client_stream
                .write_all(raw_upgrade_request("Origin: https://app.example\r\n").as_bytes())
                .expect("write upgrade");
            let raw = read_to_eof(&mut client_stream);
            assert!(raw.starts_with("HTTP/1.1 401 "), "got: {raw:?}");
            server.join().expect("server thread");
        }
    }

    #[test]
    fn verified_loopback_upgrade_spends_one_host_challenge_binds_key_and_carries_identity() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);
        let handshake_call = CallId::of(&[b"ws-verified-handshake-1"]);
        let presented = sign_for_host_challenge(&mut host, handshake_call);
        let expected_key = match &presented {
            Presented::Key { key, .. } => *key,
            _ => unreachable!(),
        };
        assert!(host.asked.contains_key(&handshake_call));

        let proof_hex = encode_proof(&presented);
        let (client_stream, server_stream, peer) = loopback_pair();

        let server = thread::spawn(move || {
            let mut admitted = accept(server_stream, peer, limits(None), |req| {
                assert_eq!(req.peer(), peer);
                let presented = decode_proof_header(req)?;
                bind_connection_key(&mut host, handshake_call, &presented).map_err(AuthDenied::from)
            })
            .expect("verified loopback upgrade succeeds");

            // The one handshake challenge has been spent from host.asked.
            assert!(!host.asked.contains_key(&handshake_call));
            // The admitted connection carries the Gate-bound key, not the client-chosen id.
            assert_eq!(admitted.actor().key(), expected_key);
            assert!(admitted.wire().peer().is_empty());

            // Multiple messages/calls run on the single admitted BoundKey without a per-message
            // challenge.
            let mut handled = Vec::new();
            admitted
                .pump(|bound, frame| {
                    assert_eq!(bound.key(), expected_key);
                    let verb = match frame.id {
                        1 => vault_verbs::READ,
                        2 => setting_verbs::LIST,
                        other => panic!("unexpected call id {other}"),
                    };
                    let req = CallReq {
                        call: CallId::of(&[b"ws-bound-msg", &frame.id.to_le_bytes()]),
                        verb,
                        input: ActInput {
                            args: postcard::to_allocvec(&()).expect("empty args"),
                            ..ActInput::default()
                        }
                        .encode(),
                        presented: Presented::OneMachine,
                        for_whom: None,
                        place: core_vault::log::log_place(),
                    };
                    let now = host.clock.now();
                    let answer = host.gate.call_bound(bound, req, now);
                    match answer {
                        CallAnswer::Done { output, .. } => {
                            handled.push(frame.id);
                            Ok(output)
                        }
                        other => panic!("expected Done for bound call, got: {other:?}"),
                    }
                })
                .expect("pump finishes on close");
            assert!(host.asked.is_empty(), "no per-message challenges issued");
            handled
        });

        let mut request = "ws://127.0.0.1/door?connection_id=client-spoof"
            .into_client_request()
            .expect("client request");
        request.headers_mut().insert(
            TEST_PROOF_HEADER,
            proof_hex.parse().expect("valid header value"),
        );
        request.headers_mut().insert(
            "X-Connection-Id",
            "client-spoof".parse().expect("valid header value"),
        );
        request.headers_mut().insert(
            "Sec-WebSocket-Extensions",
            "permessage-deflate".parse().expect("valid header value"),
        );

        let (mut socket, response) = client(request, client_stream).expect("upgrade accepted");
        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        assert!(
            !response.headers().contains_key("sec-websocket-extensions"),
            "permessage-deflate must not be negotiated"
        );

        for id in [1u64, 2u64] {
            let call = ClientFrame {
                kind: "rpc.request".into(),
                id,
                seq: 0,
                last: None,
                payload: Vec::new(),
            };
            socket
                .send(Message::binary(call.encode().expect("encode call")))
                .expect("send call");
            let mut combined = Vec::new();
            let mut expected_seq = 0;
            loop {
                let Message::Binary(bytes) = socket.read().expect("read reply") else {
                    panic!("expected binary response");
                };
                let frame = ClientFrame::decode(&bytes).expect("decode reply");
                assert_eq!(frame.kind, "rpc.response");
                assert_eq!(frame.id, id);
                assert_eq!(frame.seq, expected_seq);
                combined.extend_from_slice(&frame.payload);
                if frame.last == Some(true) {
                    break;
                }
                expected_seq += 1;
            }
            assert!(!combined.is_empty(), "Gate read {id} returned output");
        }

        socket.close(None).expect("close socket");
        let _ = socket.read();
        assert_eq!(server.join().expect("server thread"), vec![1, 2]);
    }

    #[test]
    fn verified_upgrade_with_browser_origin_from_any_address_admits_bound_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);

        let cases = [
            (
                b"ws-origin-loopback".as_slice(),
                None,
                "https://app.example",
            ),
            (
                b"ws-origin-remote".as_slice(),
                Some(SocketAddr::new(
                    IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)),
                    50_001,
                )),
                "https://app.example",
            ),
        ];

        for (label, peer_override, origin) in cases {
            let handshake_call = CallId::of(&[label]);
            let presented = sign_for_host_challenge(&mut host, handshake_call);
            let expected_key = match &presented {
                Presented::Key { key, .. } => *key,
                _ => unreachable!(),
            };
            let proof_hex = encode_proof(&presented);
            let (client_stream, server_stream, actual_peer) = loopback_pair();
            let peer = peer_override.unwrap_or(actual_peer);

            let client_handle = thread::spawn(move || {
                let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
                req.headers_mut()
                    .insert("Origin", origin.parse().expect("valid origin"));
                req.headers_mut()
                    .insert(TEST_PROOF_HEADER, proof_hex.parse().unwrap());
                let (mut ws, resp) =
                    client(req, client_stream).expect("verified browser-Origin upgrade admitted");
                assert_eq!(resp.status(), StatusCode::SWITCHING_PROTOCOLS);
                let call = ClientFrame {
                    kind: "rpc.request".into(),
                    id: 1,
                    seq: 0,
                    last: None,
                    payload: Vec::new(),
                };
                ws.send(Message::binary(call.encode().unwrap())).unwrap();
                let Message::Binary(bytes) = ws.read().unwrap() else {
                    panic!("expected binary response");
                };
                let reply = ClientFrame::decode(&bytes).unwrap();
                assert_eq!(reply.kind, "rpc.response");
                assert_eq!(reply.id, 1);
                assert!(!reply.payload.is_empty());
                ws.close(None).unwrap();
                let _ = ws.read();
            });

            let mut admitted = accept_with(
                server_stream,
                peer,
                Limits::default(),
                HostKeyVerifier {
                    host: &mut host,
                    call: handshake_call,
                },
            )
            .expect("verified upgrade with browser Origin admitted regardless of peer address");
            assert_eq!(admitted.actor().key(), expected_key);
            admitted
                .pump(|bound, _frame| {
                    assert_eq!(bound.key(), expected_key);
                    let req = CallReq {
                        call: CallId::of(&[b"ws-origin-call", label]),
                        verb: vault_verbs::READ,
                        input: ActInput {
                            args: postcard::to_allocvec(&()).expect("empty args"),
                            ..ActInput::default()
                        }
                        .encode(),
                        presented: Presented::OneMachine,
                        for_whom: None,
                        place: core_vault::log::log_place(),
                    };
                    let now = host.clock.now();
                    match host.gate.call_bound(bound, req, now) {
                        CallAnswer::Done { output, .. } => Ok(output),
                        other => panic!("expected Done, got: {other:?}"),
                    }
                })
                .expect("pump closes cleanly");
            client_handle.join().unwrap();
        }
    }

    #[test]
    fn reconnect_cannot_replay_spent_challenge_and_must_prove_anew() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);

        // First connection proves challenge 1 and succeeds.
        let call_1 = CallId::of(&[b"ws-connect-1"]);
        let proof_1 = sign_for_host_challenge(&mut host, call_1);
        let proof_1_hex = encode_proof(&proof_1);
        let expected_key = match &proof_1 {
            Presented::Key { key, .. } => *key,
            _ => unreachable!(),
        };

        let (c1, s1, p1) = loopback_pair();
        let client_1 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, proof_1_hex.parse().unwrap());
            let (mut ws, resp) = client(req, c1).expect("first connect succeeds");
            assert_eq!(resp.status(), StatusCode::SWITCHING_PROTOCOLS);
            ws.close(None).unwrap();
        });
        let admitted_1 = accept_with(
            s1,
            p1,
            Limits::default(),
            HostKeyVerifier {
                host: &mut host,
                call: call_1,
            },
        )
        .expect("first upgrade admitted");
        assert_eq!(admitted_1.actor().key(), expected_key);
        client_1.join().unwrap();
        drop(admitted_1);

        // Reconnect attempt replaying the exact first proof must fail with HTTP 401.
        let replay_hex = encode_proof(&proof_1);
        let (c2, s2, p2) = loopback_pair();
        let client_2 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, replay_hex.parse().unwrap());
            let err = client(req, c2).expect_err("replayed proof must be refused");
            match err {
                HandshakeError::Failure(WsError::Http(resp)) => {
                    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                }
                other => panic!("expected HTTP 401 on replay, got: {other:?}"),
            }
        });
        let replay = accept(s2, p2, Limits::default(), |req| {
            let presented = decode_proof_header(req)?;
            bind_connection_key(&mut host, call_1, &presented).map_err(AuthDenied::from)
        });
        assert!(matches!(replay, Err(UpgradeError::Unauthorized(_))));
        client_2.join().unwrap();

        // Presenting a signature for an unissued challenge (never registered in host.asked)
        // must also fail with HTTP 401 — never fabricated from the current clock.
        let unissued_call = CallId::of(&[b"ws-never-issued"]);
        let unissued_times = host.clock.now();
        let unissued_proof = host
            .gate
            .present_signing_key(unissued_call, unissued_times)
            .expect("sign unissued");
        let unissued_hex = encode_proof(&unissued_proof);
        let (c3, s3, p3) = loopback_pair();
        let client_3 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, unissued_hex.parse().unwrap());
            let err = client(req, c3).expect_err("unissued challenge must be refused");
            match err {
                HandshakeError::Failure(WsError::Http(resp)) => {
                    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                }
                other => panic!("expected HTTP 401 on unissued challenge, got: {other:?}"),
            }
        });
        let unissued = accept(s3, p3, Limits::default(), |req| {
            let presented = decode_proof_header(req)?;
            bind_connection_key(&mut host, unissued_call, &presented).map_err(AuthDenied::from)
        });
        assert!(matches!(unissued, Err(UpgradeError::Unauthorized(_))));
        client_3.join().unwrap();

        // Reconnect with a fresh challenge from Host::challenge proves anew and succeeds.
        let call_2 = CallId::of(&[b"ws-connect-2"]);
        let proof_2 = sign_for_host_challenge(&mut host, call_2);
        let proof_2_hex = encode_proof(&proof_2);
        let (c4, s4, p4) = loopback_pair();
        let client_4 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, proof_2_hex.parse().unwrap());
            let (mut ws, resp) = client(req, c4).expect("fresh reconnect succeeds");
            assert_eq!(resp.status(), StatusCode::SWITCHING_PROTOCOLS);
            ws.close(None).unwrap();
        });
        let admitted_2 = accept(s4, p4, Limits::default(), |req| {
            let presented = decode_proof_header(req)?;
            bind_connection_key(&mut host, call_2, &presented).map_err(AuthDenied::from)
        })
        .expect("fresh reconnect admitted");
        assert_eq!(admitted_2.actor().key(), expected_key);
        assert!(!host.asked.contains_key(&call_2));
        client_4.join().unwrap();
        drop(admitted_2);
    }

    #[test]
    fn bad_signature_stranger_key_non_key_and_wrong_vault_all_get_401_and_spend_challenge() {
        let dir_a = tempfile::tempdir().expect("tempdir a");
        let dir_b = tempfile::tempdir().expect("tempdir b");
        let mut host_a = open_host(&dir_a);
        let mut host_b = open_host(&dir_b);

        // 1. Wrong signature spends the issued challenge; even a later valid signature for the
        // same challenge id is refused with 401.
        let call_bad = CallId::of(&[b"ws-bad-sig"]);
        let valid_for_bad = sign_for_host_challenge(&mut host_a, call_bad);
        let wrong_call = CallId::of(&[b"ws-wrong-call"]);
        let wrong_sig = host_a
            .gate
            .present_signing_key(wrong_call, host_a.asked[&call_bad])
            .expect("sign wrong call");
        let wrong_hex = encode_proof(&wrong_sig);
        let (c1, s1, p1) = loopback_pair();
        let t1 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, wrong_hex.parse().unwrap());
            match client(req, c1) {
                Err(HandshakeError::Failure(WsError::Http(resp))) => {
                    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                }
                other => panic!("expected 401, got: {other:?}"),
            }
        });
        assert!(matches!(
            accept(s1, p1, Limits::default(), |req| {
                let presented = decode_proof_header(req)?;
                bind_connection_key(&mut host_a, call_bad, &presented).map_err(AuthDenied::from)
            }),
            Err(UpgradeError::Unauthorized(_))
        ));
        t1.join().unwrap();
        assert!(!host_a.asked.contains_key(&call_bad));
        assert!(bind_connection_key(&mut host_a, call_bad, &valid_for_bad).is_err());

        // 2. Cryptographically valid signature by an unenrolled stranger key gets 401.
        let call_stranger = CallId::of(&[b"ws-stranger"]);
        let challenge = host_a.challenge(call_stranger);
        let mut stranger_ks = Keystore::in_memory();
        let stranger_handle = stranger_ks.generate();
        let stranger_pub = stranger_ks.public(&stranger_handle).expect("stranger pub");
        let stranger_sig = stranger_ks
            .sign(&stranger_handle, PURPOSE_CALLER_PROOF, &challenge.message())
            .expect("stranger signs");
        let stranger_hex = encode_proof(&Presented::Key {
            key: stranger_pub,
            signature: stranger_sig,
        });
        let (c2, s2, p2) = loopback_pair();
        let t2 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, stranger_hex.parse().unwrap());
            match client(req, c2) {
                Err(HandshakeError::Failure(WsError::Http(resp))) => {
                    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                }
                other => panic!("expected 401, got: {other:?}"),
            }
        });
        assert!(matches!(
            accept(s2, p2, Limits::default(), |req| {
                let presented = decode_proof_header(req)?;
                bind_connection_key(&mut host_a, call_stranger, &presented)
                    .map_err(AuthDenied::from)
            }),
            Err(UpgradeError::Unauthorized(_))
        ));
        t2.join().unwrap();

        // 3. Non-key proof (Presented::OneMachine) gets 401.
        let call_one = CallId::of(&[b"ws-one-machine"]);
        let _ = host_a.challenge(call_one);
        let (c3, s3, p3) = loopback_pair();
        let t3 = thread::spawn(move || match client("ws://127.0.0.1/door", c3) {
            Err(HandshakeError::Failure(WsError::Http(resp))) => {
                assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
            }
            other => panic!("expected 401, got: {other:?}"),
        });
        assert!(matches!(
            accept(s3, p3, Limits::default(), |_req| {
                bind_connection_key(&mut host_a, call_one, &Presented::OneMachine)
                    .map_err(AuthDenied::from)
            }),
            Err(UpgradeError::Unauthorized(_))
        ));
        t3.join().unwrap();

        // 4. Proof signed for vault B presented against vault A gets 401.
        let call_vault = CallId::of(&[b"ws-cross-vault"]);
        let _ = host_a.challenge(call_vault);
        let proof_b = sign_for_host_challenge(&mut host_b, call_vault);
        let proof_b_hex = encode_proof(&proof_b);
        let (c4, s4, p4) = loopback_pair();
        let t4 = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert(TEST_PROOF_HEADER, proof_b_hex.parse().unwrap());
            match client(req, c4) {
                Err(HandshakeError::Failure(WsError::Http(resp))) => {
                    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                }
                other => panic!("expected 401, got: {other:?}"),
            }
        });
        assert!(matches!(
            accept(s4, p4, Limits::default(), |req| {
                let presented = decode_proof_header(req)?;
                bind_connection_key(&mut host_a, call_vault, &presented).map_err(AuthDenied::from)
            }),
            Err(UpgradeError::Unauthorized(_))
        ));
        t4.join().unwrap();
    }

    #[test]
    fn adapter_imposes_no_origin_policy_and_applies_decoded_limit_to_socket() {
        // Both an arbitrary Origin header and an omitted Origin header are passed through to the
        // host verifier unchanged without the adapter inventing an Origin policy.
        for origin in [None, Some("https://unlisted.example:8443")] {
            let (c, s, p) = loopback_pair();
            let expected_origin = origin.map(str::to_owned);
            let t = thread::spawn(move || {
                let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
                if let Some(value) = origin {
                    req.headers_mut().insert("Origin", value.parse().unwrap());
                }
                let (mut ws, resp) = client(req, c).expect("verifier-accepted upgrade succeeds");
                assert_eq!(resp.status(), StatusCode::SWITCHING_PROTOCOLS);
                // Exceed the connection decoded limit (128 bytes) to verify a set limit refuses.
                ws.send(Message::binary(vec![0u8; 256])).unwrap();
                let _ = ws.close(None);
            });
            let mut admitted = accept(s, p, limits(Some(128)), |req| {
                let seen = req
                    .request()
                    .headers()
                    .get("origin")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                assert_eq!(seen, expected_origin);
                Ok::<_, AuthDenied>("verified-actor")
            })
            .expect("upgrade admitted");
            assert_eq!(*admitted.actor(), "verified-actor");
            assert_eq!(
                admitted.wire().tx.socket.get_config().max_frame_size,
                Some(128)
            );
            assert_eq!(
                admitted.wire().tx.socket.get_config().max_message_size,
                Some(128)
            );
            let err = admitted.wire_mut().receive().unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            t.join().unwrap();
        }

        // With no decoded limit set (`Limits::default()`), library frame and message caps are
        // unset too.
        let (c, s, p) = loopback_pair();
        let t = thread::spawn(move || {
            let mut req = "ws://127.0.0.1/door".into_client_request().unwrap();
            req.headers_mut()
                .insert("Origin", "https://app.example".parse().unwrap());
            let (mut ws, resp) = client(req, c).expect("upgrade succeeds");
            assert_eq!(resp.status(), StatusCode::SWITCHING_PROTOCOLS);
            let _ = ws.close(None);
        });
        let admitted = accept(s, p, Limits::default(), |_req| {
            Ok::<_, AuthDenied>("verified-actor")
        })
        .expect("upgrade admitted");
        assert_eq!(admitted.wire().tx.socket.get_config().max_frame_size, None);
        assert_eq!(
            admitted.wire().tx.socket.get_config().max_message_size,
            None
        );
        t.join().unwrap();
    }

    fn any_ip() -> impl Strategy<Value = IpAddr> {
        prop_oneof![
            any::<[u8; 4]>().prop_map(|o| IpAddr::V4(Ipv4Addr::from(o))),
            any::<[u8; 4]>().prop_map(|o| IpAddr::V6(Ipv4Addr::from(o).to_ipv6_mapped())),
            any::<[u16; 8]>().prop_map(|s| IpAddr::V6(Ipv6Addr::from(s))),
        ]
    }

    proptest! {
        #[test]
        fn unverified_upgrade_never_switches_protocols_for_any_headers_or_peer(
            peer_ip in prop_oneof![
                Just(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                Just(IpAddr::V6(Ipv6Addr::LOCALHOST)),
                Just(IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped())),
                any_ip(),
            ],
            port in any::<u16>(),
            conn_id in "[a-zA-Z0-9_-]{0,24}",
            origin in proptest::option::of("https?://[a-z0-9.-]{1,20}"),
            forwarded in "[0-9a-zA-Z.,:= ]{0,24}",
        ) {
            let peer = SocketAddr::new(peer_ip, port);
            let mut extra = format!(
                "X-Connection-Id: {conn_id}\r\nX-Forwarded-For: {forwarded}\r\n"
            );
            if let Some(origin) = origin {
                extra.push_str(&format!("Origin: {origin}\r\n"));
            }
            let raw_req = raw_upgrade_request(&extra);
            let (stream, outgoing) = MemoryStream::new(raw_req.into_bytes());
            let called = Arc::new(AtomicUsize::new(0));
            let called_cb = Arc::clone(&called);

            let outcome = accept(stream, peer, Limits::default(), |_req| {
                called_cb.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(AuthDenied::new("denied"))
            });
            let written = String::from_utf8(outgoing.lock().unwrap().clone()).unwrap();
            let lower = written.to_ascii_lowercase();
            prop_assert!(!written.contains("101"));
            prop_assert!(!lower.contains("sec-websocket-accept"));
            prop_assert!(!lower.contains("\r\nupgrade:"));
            prop_assert!(matches!(outcome, Err(UpgradeError::Unauthorized(_))));
            prop_assert_eq!(called.load(Ordering::SeqCst), 1);
            prop_assert!(written.starts_with("HTTP/1.1 401 "));
        }
    }

    fn encode_masked_client_frame(frame: &ClientFrame) -> Vec<u8> {
        let bytes = frame.encode().expect("encode client frame");
        let mut client = WebSocket::from_raw_socket(Cursor::new(Vec::new()), Role::Client, None);
        client
            .send(Message::binary(bytes))
            .expect("write masked binary frame");
        client.into_inner().into_inner()
    }

    fn read_http_head(stream: &mut TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).expect("read HTTP header byte");
            head.push(byte[0]);
        }
        String::from_utf8(head).expect("utf-8 HTTP response head")
    }

    #[test]
    fn accept_preserves_pipelined_full_frame_after_upgrade() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);
        let handshake_call = CallId::of(&[b"ws-pipelined-full"]);
        let presented = sign_for_host_challenge(&mut host, handshake_call);
        let expected_key = match &presented {
            Presented::Key { key, .. } => *key,
            _ => unreachable!(),
        };
        let proof_hex = encode_proof(&presented);

        let pipelined = ClientFrame {
            kind: "rpc.request".into(),
            id: 9,
            seq: 0,
            last: None,
            payload: b"pipelined-full-rpc".to_vec(),
        };
        let after_101 = ClientFrame {
            kind: "rpc.request".into(),
            id: 10,
            seq: 0,
            last: Some(true),
            payload: b"sent-after-101".to_vec(),
        };
        let pipelined_raw = encode_masked_client_frame(&pipelined);

        let (mut client_stream, server_stream, peer) = loopback_pair();
        let server = thread::spawn(move || {
            let mut admitted = accept_with(
                server_stream,
                peer,
                limits(None),
                HostKeyVerifier {
                    host: &mut host,
                    call: handshake_call,
                },
            )
            .expect("verified pipelined upgrade succeeds");
            assert_eq!(admitted.actor().key(), expected_key);
            let first = admitted
                .wire_mut()
                .receive()
                .expect("receive pipelined frame");
            let second = admitted
                .wire_mut()
                .receive()
                .expect("receive subsequent frame");
            (first, second)
        });

        let mut combined =
            raw_upgrade_request(&format!("{TEST_PROOF_HEADER}: {proof_hex}\r\n")).into_bytes();
        combined.extend_from_slice(&pipelined_raw);
        client_stream
            .write_all(&combined)
            .expect("write upgrade + pipelined frame in one write_all");
        client_stream.flush().expect("flush pipelined write");

        let head = read_http_head(&mut client_stream);
        assert!(head.starts_with("HTTP/1.1 101 "), "got: {head:?}");
        assert!(
            head.to_ascii_lowercase().contains("sec-websocket-accept:"),
            "got: {head:?}"
        );

        let mut ws = WebSocket::from_raw_socket(client_stream, Role::Client, None);
        ws.send(Message::binary(
            after_101.encode().expect("encode second frame"),
        ))
        .expect("send second frame");
        let _ = ws.close(None);

        let (first, second) = server.join().expect("server thread");
        assert_eq!(first.kind, pipelined.kind);
        assert_eq!(first.id, pipelined.id);
        assert_eq!(first.seq, pipelined.seq);
        assert_eq!(first.last, pipelined.last);
        assert_eq!(first.payload, pipelined.payload);
        assert_eq!(second.kind, after_101.kind);
        assert_eq!(second.id, after_101.id);
        assert_eq!(second.seq, after_101.seq);
        assert_eq!(second.last, after_101.last);
        assert_eq!(second.payload, after_101.payload);
    }

    #[test]
    fn accept_preserves_pipelined_partial_frame_after_upgrade() {
        for split in [1usize, 3, 6, 12] {
            let expected = ClientFrame {
                kind: "rpc.request".into(),
                id: 100 + split as u64,
                seq: 0,
                last: Some(true),
                payload: b"pipelined-partial-frame-payload".to_vec(),
            };
            let raw_frame = encode_masked_client_frame(&expected);
            assert!(split < raw_frame.len());

            let (mut client_stream, server_stream, peer) = loopback_pair();
            let server = thread::spawn(move || {
                let mut admitted = accept(server_stream, peer, limits(None), |_req| {
                    Ok::<_, AuthDenied>("verified-actor")
                })
                .expect("verified upgrade with partial pipelined frame succeeds");
                admitted
                    .wire_mut()
                    .receive()
                    .expect("reassemble partial pipelined frame")
            });

            let mut first_write = raw_upgrade_request("").into_bytes();
            first_write.extend_from_slice(&raw_frame[..split]);
            client_stream
                .write_all(&first_write)
                .expect("write upgrade + partial frame");
            client_stream.flush().expect("flush partial write");

            let head = read_http_head(&mut client_stream);
            assert!(head.starts_with("HTTP/1.1 101 "), "got: {head:?}");

            client_stream
                .write_all(&raw_frame[split..])
                .expect("write remaining frame bytes");
            client_stream.flush().expect("flush remaining bytes");

            let received = server.join().expect("server thread");
            assert_eq!(received.kind, expected.kind);
            assert_eq!(received.id, expected.id);
            assert_eq!(received.seq, expected.seq);
            assert_eq!(received.last, expected.last);
            assert_eq!(received.payload, expected.payload);
        }
    }

    #[test]
    fn accept_refuses_unverified_and_oversized_pipelined_upgrades_before_101() {
        let pipelined_raw = encode_masked_client_frame(&ClientFrame {
            kind: "rpc.request".into(),
            id: 77,
            seq: 0,
            last: None,
            payload: b"must-never-dispatch".to_vec(),
        });

        // 1. Unverified upgrade with a pipelined binary RPC frame gets HTTP 401 and never admits.
        {
            let (mut client_stream, server_stream, peer) = loopback_pair();
            let server = thread::spawn(move || {
                let outcome = accept(server_stream, peer, Limits::default(), |_req| {
                    Err::<(), _>(AuthDenied::new("denied"))
                });
                assert!(matches!(outcome, Err(UpgradeError::Unauthorized(_))));
            });
            let mut combined = raw_upgrade_request("").into_bytes();
            combined.extend_from_slice(&pipelined_raw);
            client_stream
                .write_all(&combined)
                .expect("write unverified pipelined upgrade");
            client_stream.flush().expect("flush unverified write");

            let raw = read_to_eof(&mut client_stream);
            let lower = raw.to_ascii_lowercase();
            assert!(raw.starts_with("HTTP/1.1 401 "), "got: {raw:?}");
            assert!(!raw.contains("101"), "got: {raw:?}");
            assert!(!lower.contains("sec-websocket-accept"), "got: {raw:?}");
            server.join().expect("server thread");
        }

        // 2. Oversized (> 64 KiB) upgrade request is rejected before verifier or 101.
        {
            let mut oversized = b"GET /door HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Pad: ".to_vec();
            oversized.resize(70 * 1024, b'a');
            oversized.extend_from_slice(b"\r\n\r\n");
            let (stream, outgoing) = MemoryStream::new(oversized);
            let peer = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 50_100);
            let called = Arc::new(AtomicUsize::new(0));
            let called_cb = Arc::clone(&called);
            let outcome = accept(stream, peer, Limits::default(), |_req| {
                called_cb.fetch_add(1, Ordering::SeqCst);
                Ok::<_, AuthDenied>(())
            });
            match outcome {
                Err(UpgradeError::Handshake(err)) => {
                    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
                }
                Err(other) => panic!("expected Handshake(InvalidData), got: {other:?}"),
                Ok(_) => panic!("expected Handshake(InvalidData), got Ok(Admitted)"),
            }
            assert_eq!(called.load(Ordering::SeqCst), 0);
            assert!(outgoing.lock().unwrap().is_empty());
        }

        // 3. Malformed upgrade (missing Sec-WebSocket-Key) with pipelined bytes is rejected
        // before verifier or 101.
        {
            let mut malformed = b"GET /door HTTP/1.1\r\n\
                Host: 127.0.0.1\r\n\
                Upgrade: websocket\r\n\
                Connection: Upgrade\r\n\
                Sec-WebSocket-Version: 13\r\n\
                \r\n"
                .to_vec();
            malformed.extend_from_slice(&pipelined_raw);
            let (stream, outgoing) = MemoryStream::new(malformed);
            let peer = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 50_101);
            let called = Arc::new(AtomicUsize::new(0));
            let called_cb = Arc::clone(&called);
            let outcome = accept(stream, peer, Limits::default(), |_req| {
                called_cb.fetch_add(1, Ordering::SeqCst);
                Ok::<_, AuthDenied>(())
            });
            match outcome {
                Err(UpgradeError::Handshake(err)) => {
                    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
                }
                Err(other) => panic!("expected Handshake(InvalidData), got: {other:?}"),
                Ok(_) => panic!("expected Handshake(InvalidData), got Ok(Admitted)"),
            }
            assert_eq!(called.load(Ordering::SeqCst), 0);
            assert!(outgoing.lock().unwrap().is_empty());
        }
    }

    proptest! {
        #[test]
        fn every_encoded_http_refusal_parses_as_a_whole_http_answer(
            code in prop_oneof![400u16..=418, 421u16..=426, 428u16..=429, 431u16..=431, 451u16..=451, 500u16..=505],
            word in prop::option::of(r"[a-z][a-z0-9_]{0,15}\.[a-z][a-z0-9_]{0,24}"),
            body in prop::option::of(".*"),
        ) {
            use tungstenite::handshake::client::Response as ClientResponse;
            use tungstenite::handshake::machine::TryParse;

            let status = StatusCode::from_u16(code).unwrap();
            let raw = encode_http_refusal(status, word.as_deref(), body.as_deref())
                .expect("4xx/5xx refusal encodes");
            let parsed = ClientResponse::try_parse(&raw)
                .expect("encoded refusal must parse as valid HTTP/1.1")
                .expect("encoded refusal must hold a complete HTTP head");
            let (head_len, resp) = parsed;
            prop_assert!(raw[..head_len].ends_with(b"\r\n\r\n"));
            let head_text = std::str::from_utf8(&raw[..head_len]).unwrap();
            for line in head_text.split("\r\n").skip(1).filter(|l| !l.is_empty()) {
                prop_assert!(
                    !line.starts_with(char::is_whitespace),
                    "header line must not start with whitespace: {line:?}"
                );
            }
            prop_assert_eq!(resp.status(), status);
            prop_assert_eq!(
                resp.headers().get("Connection").and_then(|v| v.to_str().ok()),
                Some("close")
            );
            prop_assert_eq!(
                resp.headers().get("Cache-Control").and_then(|v| v.to_str().ok()),
                Some("no-store")
            );
            prop_assert!(!resp.headers().contains_key("Upgrade"));
            prop_assert!(!resp.headers().contains_key("Sec-WebSocket-Accept"));
            prop_assert_eq!(
                resp.headers()
                    .get(host_door_client::REFUSAL_HEADER)
                    .and_then(|v| v.to_str().ok()),
                word.as_deref()
            );
            let expected_body = body.as_deref().unwrap_or("");
            let content_length: usize = resp
                .headers()
                .get("Content-Length")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse().ok())
                .expect("numeric Content-Length header");
            prop_assert_eq!(content_length, expected_body.len());
            prop_assert_eq!(&raw[head_len..], expected_body.as_bytes());
        }
    }
}
