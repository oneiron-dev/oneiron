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
pub(crate) mod tests {
    use super::*;
    use crate::Opening;
    use crate::ws::tests::{frame, masked, read_whole, send, theirs};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use core_base::hex;
    use core_gate::core_body::part_a::setting as setting_verbs;
    use core_gate::core_body::part_b::vault as vault_verbs;
    use core_gate::types::{CallAnswer, CallReq};
    use core_pack_api::ActInput;
    use core_people::proof::PURPOSE_CALLER_PROOF;
    use core_secret::Keystore;
    use host_door_client::Caller;
    use proofs_host::Machine;
    use proptest::prelude::*;
    use std::io::{Read, Write};
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
    use std::num::NonZeroUsize;
    use std::thread;
    use std::time::Duration;
    use tungstenite::client::IntoClientRequest;
    use tungstenite::handshake::HandshakeError;
    use tungstenite::{Error as WsError, Message, WebSocket, client};

    const TEST_PROOF_HEADER: &str = "X-Oneiron-Proof";

    const URL: &str = "ws://127.0.0.1/door";
    const ORIGIN: &str = "https://app.example";
    const REMOTE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)), 50003);

    fn open_host() -> (Machine, Host) {
        let machine = Machine::new();
        let host = Host::open(Opening {
            first_person: "Owner".into(),
            clock: machine.opening().clock,
            ..Opening::on_this_machine(machine.data(), machine.keys())
        })
        .unwrap();
        machine.at(10_000);
        (machine, host)
    }

    fn pair(listener: TcpListener) -> (TcpStream, TcpStream, SocketAddr) {
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, peer) = listener.accept().unwrap();
        for stream in [&client, &server] {
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
        }
        (client, server, peer)
    }

    fn loopback() -> (TcpStream, TcpStream, SocketAddr) {
        pair(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap())
    }

    fn signed(host: &mut Host, call: CallId) -> Caller {
        let challenge = host.challenge(call);
        let at = host.asked.lock()[&call];
        let proof = host.gate.present_signing_key(call, at).unwrap();
        let caller = key_proof(proof);
        assert!(core_secret::verify(
            &caller.key,
            PURPOSE_CALLER_PROOF,
            &challenge.message(),
            &caller.signature
        ));
        caller
    }

    fn key_proof(proof: Presented) -> Caller {
        let Presented::Key { key, signature } = proof else {
            panic!("expected key")
        };
        Caller {
            key,
            signature,
            second: None,
        }
    }

    fn encode(proof: &Caller) -> String {
        hex::encode(&serde_json::to_vec(proof).unwrap())
    }

    fn request(proof: &Caller) -> Request {
        let mut req = URL.into_client_request().unwrap();
        req.headers_mut()
            .insert(TEST_PROOF_HEADER, encode(proof).parse().unwrap());
        req
    }

    pub(crate) fn verify(
        host: &mut Host,
        call: CallId,
        request: UpgradeRequest<'_>,
    ) -> Result<BoundKey, AuthDenied> {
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

        let proof = Presented::Key {
            key: caller.key,
            signature: caller.signature,
        };
        bind_connection_key(host, call, &proof).map_err(AuthDenied::from)
    }

    type Socket = WebSocket<TcpStream>;
    fn handshake<A>(
        req: Request,
        peer: Option<SocketAddr>,
        limits: Limits,
        verify: impl FnOnce(UpgradeRequest<'_>) -> Result<A, AuthDenied>,
    ) -> Result<(Admitted<TcpStream, A>, Socket), UpgradeError> {
        let (c, s, actual) = loopback();
        let peer = peer.unwrap_or(actual);
        let remote = thread::spawn(move || client(req, c));
        let accepted = accept_with(s, peer, limits, |context: UpgradeRequest<'_>| {
            assert_eq!(context.peer(), peer);
            verify(context)
        });
        match (accepted, remote.join().unwrap()) {
            (Ok(admitted), Ok((client, resp))) => {
                assert_eq!(resp.status(), StatusCode::SWITCHING_PROTOCOLS);
                assert!(!resp.headers().contains_key("sec-websocket-extensions"));
                Ok((admitted, client))
            }
            (
                Err(err @ UpgradeError::Unauthorized(_)),
                Err(HandshakeError::Failure(WsError::Http(resp))),
            ) => {
                assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
                assert!(!resp.headers().contains_key("sec-websocket-accept"));
                assert!(!resp.headers().contains_key("upgrade"));
                Err(err)
            }
            (_, other) => panic!("unexpected upgrade response {other:?}"),
        }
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

    fn assert_unauthorized(raw: &str) {
        assert!(raw.starts_with("HTTP/1.1 401 "), "{raw}");
        let lower = raw.to_ascii_lowercase();
        for absent in ["101", "sec-websocket-accept", "\r\nupgrade:"] {
            assert!(!lower.contains(absent), "{raw}");
        }
    }

    fn refused_raw(
        (mut c, s, actual): (TcpStream, TcpStream, SocketAddr),
        peer: Option<SocketAddr>,
        extra: &str,
        tail: &[u8],
    ) {
        assert!(actual.ip().is_loopback());
        let bytes = [raw_upgrade_request(extra).as_bytes(), tail].concat();
        c.write_all(&bytes).unwrap();
        let result = accept(s, peer.unwrap_or(actual), Limits::default(), |_| {
            Err::<(), _>(AuthDenied::new("missing authentication"))
        });
        assert!(matches!(result, Err(UpgradeError::Unauthorized(_))));
        let mut raw = String::new();
        c.read_to_string(&mut raw).unwrap();
        assert_unauthorized(&raw);
    }

    #[test]
    fn ws_server_refuse_unverified_upgrade_public() {
        let claimed = "X-Connection-Id: client-claimed-owner\r\nX-Forwarded-For: 127.0.0.1\r\n";
        refused_raw(loopback(), None, claimed, &[]);
        if let Ok(v6) = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)) {
            refused_raw(pair(v6), None, "", &[]);
        }
        let mapped = SocketAddr::new(IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped()), 50002);
        for peer in [mapped, REMOTE] {
            refused_raw(
                loopback(),
                Some(peer),
                "Origin: https://app.example\r\n",
                &[],
            );
        }

        let (_dir, mut host) = open_host();
        let call = CallId::of(&[b"ws-unauth-loopback"]);
        host.challenge(call);
        let bare = URL.into_client_request().unwrap();
        assert!(
            handshake(bare, None, Limits::default(), |req| verify(
                &mut host, call, req
            ))
            .is_err()
        );
    }

    fn read_calls(mut socket: Socket, ids: &[u64]) {
        for &id in ids {
            send(&mut socket, "rpc.request", id, &[]);
            let answer = read_whole(&mut socket);
            assert_eq!((answer.kind.as_str(), answer.id), ("rpc.response", id));
            assert!(!answer.payload.is_empty(), "empty Gate answer for {id}");
        }
        socket.close(None).unwrap();
        let _ = socket.read();
    }

    #[test]
    fn verified_loopback_upgrade_spends_one_host_challenge_binds_key_and_carries_identity() {
        let (_dir, mut host) = open_host();
        for (label, peer, origin) in [
            ("loopback", None, false),
            ("browser", None, true),
            ("remote", Some(REMOTE), true),
        ] {
            let call = CallId::of(&[label.as_bytes()]);
            let proof = signed(&mut host, call);
            assert!(host.asked.lock().contains_key(&call));
            let mut req = request(&proof);
            let mut limits = Limits::default();
            if origin {
                req.headers_mut().insert("Origin", ORIGIN.parse().unwrap());
            } else {
                *req.uri_mut() = format!("{URL}?connection_id=client-spoof").parse().unwrap();
                req.headers_mut()
                    .insert("X-Connection-Id", "client-spoof".parse().unwrap());
                req.headers_mut().insert(
                    "Sec-WebSocket-Extensions",
                    "permessage-deflate".parse().unwrap(),
                );
                limits.chunk = NonZeroUsize::new(64).unwrap();
            }
            let (mut admitted, socket) =
                handshake(req, peer, limits, |req| verify(&mut host, call, req)).unwrap();
            assert!(!host.asked.lock().contains_key(&call));
            assert_eq!(admitted.actor().key(), proof.key);
            assert!(admitted.wire().peer().is_empty());
            let expected: &[u64] = if origin { &[1] } else { &[1, 2] };
            let client = thread::spawn(move || read_calls(socket, expected));
            let mut handled = Vec::new();
            admitted
                .pump(|bound, frame| {
                    assert_eq!(bound.key(), proof.key);
                    let verb = match frame.id {
                        1 => vault_verbs::READ,
                        2 => setting_verbs::LIST,
                        id => panic!("unexpected call {id}"),
                    };
                    let request = CallReq {
                        call: CallId::of(&[label.as_bytes(), &frame.id.to_le_bytes()]),
                        verb,
                        input: ActInput {
                            args: postcard::to_allocvec(&()).unwrap(),
                            ..ActInput::default()
                        }
                        .encode(),
                        presented: Presented::OneMachine,
                        for_whom: None,
                        place: core_vault::log::log_place(),
                    };
                    let now = host.clock.now();
                    match host.gate.call_bound(bound, request, now) {
                        CallAnswer::Done { output, .. } => {
                            handled.push(frame.id);
                            Ok(output)
                        }
                        other => panic!("expected Done, got {other:?}"),
                    }
                })
                .unwrap();
            client.join().unwrap();
            assert_eq!(handled, expected);
            assert!(host.asked.lock().is_empty(), "no per-message challenges");
        }
    }

    fn refused_proof(host: &mut Host, call: CallId, proof: &Caller) {
        let result = handshake(request(proof), None, Limits::default(), |req| {
            verify(host, call, req)
        });
        assert!(matches!(result, Err(UpgradeError::Unauthorized(_))));
        assert!(!host.asked.lock().contains_key(&call));
    }

    #[test]
    fn reconnect_cannot_replay_spent_challenge_and_must_prove_anew() {
        let (_dir, mut host) = open_host();
        let first = CallId::of(&[b"ws-connect-1"]);
        let proof = signed(&mut host, first);
        let connect = |host: &mut Host, call, caller: &Caller| {
            let (admitted, mut client) =
                handshake(request(caller), None, Limits::default(), |req| {
                    verify(host, call, req)
                })
                .unwrap();
            assert_eq!(admitted.actor().key(), proof.key);
            assert!(!host.asked.lock().contains_key(&call));
            client.close(None).unwrap();
        };
        connect(&mut host, first, &proof);
        refused_proof(&mut host, first, &proof);
        let unissued = CallId::of(&[b"ws-never-issued"]);
        let other = key_proof(
            host.gate
                .present_signing_key(unissued, host.clock.now())
                .unwrap(),
        );
        refused_proof(&mut host, unissued, &other);
        let second = CallId::of(&[b"ws-connect-2"]);
        let fresh = signed(&mut host, second);
        connect(&mut host, second, &fresh);
    }

    #[test]
    fn bad_signature_stranger_key_non_key_and_wrong_vault_all_get_401_and_spend_challenge() {
        let (_a, mut host) = open_host();
        let (_b, mut other) = open_host();
        let bad = CallId::of(&[b"ws-bad-sig"]);
        let valid = signed(&mut host, bad);
        let wrong = CallId::of(&[b"ws-wrong-call"]);
        let at = host.asked.lock()[&bad];
        let invalid = key_proof(host.gate.present_signing_key(wrong, at).unwrap());
        refused_proof(&mut host, bad, &invalid);
        refused_proof(&mut host, bad, &valid);

        let call = CallId::of(&[b"ws-stranger"]);
        let challenge = host.challenge(call);
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        let stranger = Caller {
            key: keys.public(&handle).unwrap(),
            signature: keys
                .sign(&handle, PURPOSE_CALLER_PROOF, &challenge.message())
                .unwrap(),
            second: None,
        };
        refused_proof(&mut host, call, &stranger);

        let call = CallId::of(&[b"ws-one-machine"]);
        host.challenge(call);
        let bare = URL.into_client_request().unwrap();
        let result = handshake(bare, None, Limits::default(), |_| {
            bind_connection_key(&mut host, call, &Presented::OneMachine).map_err(AuthDenied::from)
        });
        assert!(matches!(result, Err(UpgradeError::Unauthorized(_))));
        assert!(!host.asked.lock().contains_key(&call));

        let call = CallId::of(&[b"ws-cross-vault"]);
        host.challenge(call);
        refused_proof(&mut host, call, &signed(&mut other, call));
    }

    #[test]
    fn adapter_imposes_no_origin_policy_and_applies_decoded_limit_to_socket() {
        for (origin, decoded) in [
            (None, Some(128)),
            (Some("https://unlisted.example:8443"), Some(128)),
            (Some(ORIGIN), None),
        ] {
            let mut req = URL.into_client_request().unwrap();
            if let Some(value) = origin {
                req.headers_mut().insert("Origin", value.parse().unwrap());
            }
            let limits = Limits {
                decoded,
                ..Limits::default()
            };
            let (mut admitted, mut client) = handshake(req, None, limits, |context| {
                let seen = context
                    .request()
                    .headers()
                    .get("origin")
                    .map(|v| v.to_str().unwrap());
                assert_eq!(seen, origin);
                Ok("verified-actor")
            })
            .unwrap();
            assert_eq!(*admitted.actor(), "verified-actor");
            let config = admitted.wire().tx.socket.get_config();
            assert_eq!(
                (config.max_frame_size, config.max_message_size),
                (decoded, decoded)
            );
            if decoded.is_some() {
                client.send(Message::binary(vec![0u8; 256])).unwrap();
                assert_eq!(
                    admitted.wire_mut().receive().unwrap_err().kind(),
                    io::ErrorKind::InvalidData
                );
            }
            client.close(None).unwrap();
        }
    }

    struct Exchange<'a> {
        request: &'a [u8],
        answer: Vec<u8>,
    }

    impl Read for Exchange<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.request.read(buf)
        }
    }

    impl Write for Exchange<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.answer.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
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

            let mut stream = Exchange { request: raw_req.as_bytes(), answer: Vec::new() };
            let mut called = 0;
            let result = accept(&mut stream, peer, Limits::default(), |_| {
                called += 1;
                Err::<(), _>(AuthDenied::new("denied"))
            });
            prop_assert!(matches!(result.err().unwrap(), UpgradeError::Unauthorized(_)));
            prop_assert_eq!(called, 1);
            assert_unauthorized(std::str::from_utf8(&stream.answer).unwrap());
        }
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
    fn accept_preserves_pipelined_full_and_partial_frames_after_upgrade() {
        let (_dir, mut host) = open_host();
        for split in [None, Some(1), Some(3), Some(6), Some(12)] {
            let id = split.map_or(9, |n| 100 + n as u64);
            let first = match split {
                None => frame("rpc.request", id, 0, None, b"pipelined-full-rpc"),
                Some(_) => frame(
                    "rpc.request",
                    id,
                    0,
                    Some(true),
                    b"pipelined-partial-frame-payload",
                ),
            };
            let second = frame("rpc.request", id + 1, 0, Some(true), b"sent-after-101");
            let call = CallId::of(&[b"ws-pipelined", &id.to_le_bytes()]);
            let proof = signed(&mut host, call);
            let header = format!("{TEST_PROOF_HEADER}: {}\r\n", encode(&proof));
            let head = raw_upgrade_request(&header);
            let frame = masked(theirs(&first).encode().unwrap());
            let cut = split.unwrap_or(frame.len());
            let (mut c, s, peer) = loopback();
            c.write_all(&[head.as_bytes(), &frame[..cut]].concat())
                .unwrap();
            let mut accepted = accept(s, peer, Limits::default(), |req| {
                verify(&mut host, call, req)
            })
            .unwrap();
            assert_eq!(accepted.actor().key(), proof.key);
            let response = read_http_head(&mut c);
            assert!(response.starts_with("HTTP/1.1 101 "), "{response:?}");
            assert!(
                response
                    .to_ascii_lowercase()
                    .contains("sec-websocket-accept:")
            );
            c.write_all(&frame[cut..]).unwrap();
            c.write_all(&masked(theirs(&second).encode().unwrap()))
                .unwrap();
            for expected in [first, second] {
                assert_eq!(accepted.wire_mut().receive().unwrap(), expected);
            }
        }
    }

    #[test]
    fn accept_refuses_unverified_and_oversized_pipelined_upgrades_before_101() {
        let frame = masked(crate::ws::tests::envelope(
            "rpc.request",
            77,
            b"must-never-dispatch",
        ));
        refused_raw(loopback(), None, "", &frame);
        let mut oversized = b"GET /door HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Pad: ".to_vec();
        oversized.resize(70 * 1024, b'a');
        oversized.extend_from_slice(b"\r\n\r\n");
        let mut missing_key = b"GET /door HTTP/1.1\r\nHost: 127.0.0.1\r\n\
        Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\r\n"
            .to_vec();
        missing_key.extend_from_slice(&frame);
        for request in [oversized, missing_key] {
            let mut stream = Exchange {
                request: &request,
                answer: Vec::new(),
            };
            let error = accept(
                &mut stream,
                REMOTE,
                Limits::default(),
                |_| -> Result<(), AuthDenied> {
                    panic!("malformed handshake must fail before verification")
                },
            )
            .err()
            .unwrap();
            assert!(
                matches!(error, UpgradeError::Handshake(e) if e.kind() == io::ErrorKind::InvalidData)
            );
            assert!(stream.answer.is_empty());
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
            let raw = write_http_refusal(Vec::new(), status, word.as_deref(), body.as_deref())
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
