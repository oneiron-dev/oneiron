//! A blocking WebSocket door on a stream supplied by the caller. No discovery,
//! reconnect or retry: an open wire belongs to exactly one proved public key.
//!
//! Supports multiple RPC calls and live subscriptions in flight concurrently on one [`Wire`] in
//! separate ID namespaces (`rpc.request` / `rpc.response` and `sub.open` / `sub.data` /
//! `sub.close`), with optional holder-configured silence detection ([`sub::Beat`]).

pub mod batch;
pub mod codec;
pub mod peer;
pub mod rpc;
pub mod sealed;
pub mod sub;

pub use peer::{
    PEER_PROOF_HEADER, PEER_PROOF_VERSION, PeerLinkProof, ProvedPeer, WS_PEER_SEAL_REQUIRED,
    connect_peer_stream, peer_dialer_proof_message, read_and_verify_peer_greeting,
};
pub use sealed::{
    ChannelBinding, MAX_GREETING_BYTES, ProvedDoor, SEALED_GREETING_VERSION, SealedGreeting,
    SealedStream, TLS_EXPORTER_LABEL, TLS_RECORD_HANDSHAKE, WS_DOOR_CANNOT_PROVE,
    WS_DOOR_MACHINE_MISMATCH, WS_PLAIN_BEYOND_LOOPBACK_REFUSED, WireRefusalBody, WireRefusalLine,
    WsRefusal, client_tls_config, door_proof_message, refusal_word, tls13_ring_provider,
};

use crate::OwnKey;
use crate::answers::RawAnswer;
use crate::invite::{
    INVITE_PROOF_HEADER, INVITE_WRONG_DOOR, InviteError, InviteLine, InviteeProof, REFUSAL_HEADER,
};
use crate::machine::{
    MACHINE_JOIN_PROOF_HEADER, MACHINE_WRONG_DOOR, MachineJoinError, MachineLine,
};
use core_base::fingerprint::Id;
use core_machine::DeviceClass;
use core_machine::pairing::PairingAnswer;
use core_secret::PublicKey;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use tungstenite::client::{IntoClientRequest, client_with_config};
use tungstenite::error::ProtocolError;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tungstenite::{Error, Message, WebSocket};

/// Maximum number of subscription IDs in a single `sub.close_batch`.
pub const MAX_SUB_CLOSE_BATCH_IDS: usize = 256;

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: String,
    pub id: u64,
    pub seq: u64,
    pub last: Option<bool>,
    pub payload: Vec<u8>,
}

impl Frame {
    fn whole(kind: &str, id: u64, payload: Vec<u8>) -> Self {
        Self {
            kind: kind.to_owned(),
            id,
            seq: 0,
            last: None,
            payload,
        }
    }
}

/// A synchronous transport stream whose read timeout can be inspected and adjusted for
/// [`Wire::next`] / [`Wire::next_timeout`] and holder-configured [`sub::Beat`] silence checks.
pub trait TimeoutStream: Read + Write {
    fn read_timeout(&self) -> io::Result<Option<Duration>>;
    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()>;
}

impl TimeoutStream for TcpStream {
    fn read_timeout(&self) -> io::Result<Option<Duration>> {
        TcpStream::read_timeout(self)
    }

    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        TcpStream::set_read_timeout(self, dur)
    }
}

impl TimeoutStream for UnixStream {
    fn read_timeout(&self) -> io::Result<Option<Duration>> {
        UnixStream::read_timeout(self)
    }

    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        UnixStream::set_read_timeout(self, dur)
    }
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn disconnected() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "WebSocket closed")
}

fn wire_error(error: Error) -> io::Error {
    match error {
        Error::Io(e) => e,
        Error::ConnectionClosed
        | Error::AlreadyClosed
        | Error::Protocol(ProtocolError::ResetWithoutClosingHandshake) => disconnected(),
        other => io::Error::new(io::ErrorKind::InvalidData, other),
    }
}

fn is_timeout_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn finish_standing_upgrade<S: Read + Write>(
    stream: S,
    uri: &str,
    origin: Option<&str>,
    proof_json: &[u8],
    limit: Option<usize>,
) -> io::Result<WebSocket<S>> {
    let proof = core_base::hex::encode(proof_json);
    let mut request = uri.into_client_request().map_err(wire_error)?;
    request
        .headers_mut()
        .insert("X-Oneiron-Proof", proof.parse().map_err(io::Error::other)?);
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("Origin", origin.parse().map_err(io::Error::other)?);
    }
    let config = WebSocketConfig::default()
        .max_frame_size(limit)
        .max_message_size(limit);
    let (socket, response) = client_with_config(request, stream, Some(config))
        .map_err(|e| io::Error::other(e.to_string()))?;
    // We ask for no extension, so permessage-deflate cannot be agreed. tungstenite leaves it to
    // its caller to refuse a server that answers with one all the same (RFC 6455, 4.1).
    if response.headers().contains_key("Sec-WebSocket-Extensions") {
        return Err(invalid("unrequested WebSocket extension"));
    }
    Ok(socket)
}

fn upgrade<S: Read + Write>(
    mut stream: S,
    uri: &str,
    origin: Option<&str>,
    key: &OwnKey,
    limit: Option<usize>,
) -> io::Result<WebSocket<S>> {
    // The fixed-size challenge precedes HTTP. No upgrade response can follow
    // this line until we have sent the GET.
    let mut line = Vec::new();
    BufReader::new(&mut stream)
        .take(4096)
        .read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(invalid("incomplete challenge"));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&line) {
        return Err(refusal.into_io_error());
    }
    // Decode into the struct first so duplicate challenge fields cannot be hidden by a Value.
    let challenge: core_people::Challenge =
        serde_json::from_slice(&line).map_err(|_| invalid("invalid challenge"))?;
    let caller = key
        .prove(&serde_json::to_value(&challenge)?)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let proof_json = serde_json::to_vec(&caller)?;
    finish_standing_upgrade(stream, uri, origin, &proof_json, limit)
}

fn upgrade_sealed_stream<S: Read + Write>(
    mut tls: SealedStream<S>,
    binding: ChannelBinding,
    uri: &str,
    origin: Option<&str>,
    expected_machine: Id,
    key: &OwnKey,
    limit: Option<usize>,
) -> io::Result<WebSocket<SealedStream<S>>> {
    let mut line = Vec::new();
    (&mut tls)
        .take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(invalid("incomplete sealed door greeting"));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&line) {
        return Err(refusal.into_io_error());
    }
    let greeting: SealedGreeting = serde_json::from_slice(&line).map_err(|_| {
        WsRefusal::new(
            WS_DOOR_MACHINE_MISMATCH,
            "the outside door sent no valid machine proof",
        )
        .into_io_error()
    })?;
    let proved = greeting
        .verify(expected_machine, &binding)
        .map_err(WsRefusal::into_io_error)?;
    let caller = key
        .prove_sealed(proved.challenge(), proved.binding())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let proof_json = serde_json::to_vec(&caller)?;
    finish_standing_upgrade(tls, uri, origin, &proof_json, limit)
}

fn finish_invitee_upgrade<S: Read + Write>(
    stream: S,
    uri: &str,
    key: &OwnKey,
    line: &InviteLine,
    signature: core_secret::Signature,
    limit: Option<usize>,
) -> Result<WebSocket<S>, InviteError> {
    let proof = InviteeProof {
        invitation: line.invitation(),
        secret: *line.secret(),
        key: key.public(),
        signature,
    };
    let proof_json = zeroize::Zeroizing::new(
        serde_json::to_vec(&proof)
            .map_err(|e| InviteError::transport(format!("failed to encode invitee proof: {e}")))?,
    );
    let proof_hex = zeroize::Zeroizing::new(core_base::hex::encode(&proof_json));
    let mut request = uri
        .into_client_request()
        .map_err(|e| InviteError::transport(format!("invalid outside door URI: {e}")))?;
    request.headers_mut().insert(
        INVITE_PROOF_HEADER,
        proof_hex
            .parse()
            .map_err(|_| InviteError::transport("invalid invitee proof header"))?,
    );
    let config = WebSocketConfig::default()
        .max_frame_size(limit)
        .max_message_size(limit);
    let (socket, response) = match client_with_config(request, stream, Some(config)) {
        Ok(pair) => pair,
        Err(tungstenite::HandshakeError::Failure(Error::Http(resp)))
            if resp.status() == tungstenite::http::StatusCode::UNAUTHORIZED =>
        {
            if let Some(word) = resp
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|w| !w.is_empty())
            {
                return Err(InviteError::refused(
                    word,
                    "the outside door refused the invitation",
                ));
            }
            return Err(InviteError::refused(
                "people.bad_proof",
                "the outside door refused the invitee upgrade",
            ));
        }
        Err(err) => {
            return Err(InviteError::transport(format!(
                "outside door upgrade failed: {err}"
            )));
        }
    };
    if response.headers().contains_key("Sec-WebSocket-Extensions") {
        return Err(InviteError::transport("unrequested WebSocket extension"));
    }
    Ok(socket)
}

fn upgrade_invitee<S: Read + Write>(
    mut stream: S,
    uri: &str,
    key: &OwnKey,
    line: &InviteLine,
    limit: Option<usize>,
) -> Result<WebSocket<S>, InviteError> {
    let mut challenge_line = Vec::new();
    BufReader::new(&mut stream)
        .take(4096)
        .read_until(b'\n', &mut challenge_line)
        .map_err(|e| InviteError::transport(format!("failed to read door challenge: {e}")))?;
    if !challenge_line.ends_with(b"\n") {
        return Err(InviteError::transport("incomplete door challenge"));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&challenge_line) {
        return Err(InviteError::refused(refusal.word(), refusal.why()));
    }
    let challenge: core_people::Challenge = serde_json::from_slice(&challenge_line)
        .map_err(|_| InviteError::transport("invalid door challenge"))?;
    if challenge.vault != line.vault() || challenge.machine != line.machine() {
        return Err(InviteError::refused(
            INVITE_WRONG_DOOR,
            "the outside door answered for another vault or machine",
        ));
    }
    let signature = key
        .prove_invitee(&challenge, &line.invitation())
        .map_err(InviteError::key)?;
    finish_invitee_upgrade(stream, uri, key, line, signature, limit)
}

fn upgrade_invitee_sealed_stream<S: Read + Write>(
    mut tls: SealedStream<S>,
    binding: ChannelBinding,
    uri: &str,
    key: &OwnKey,
    line: &InviteLine,
    limit: Option<usize>,
) -> Result<WebSocket<SealedStream<S>>, InviteError> {
    let mut greeting_line = Vec::new();
    (&mut tls)
        .take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut greeting_line)
        .map_err(|e| InviteError::transport(format!("failed to read sealed door greeting: {e}")))?;
    if !greeting_line.ends_with(b"\n") {
        return Err(InviteError::transport("incomplete sealed door greeting"));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&greeting_line) {
        return Err(InviteError::refused(refusal.word(), refusal.why()));
    }
    let greeting: SealedGreeting = serde_json::from_slice(&greeting_line).map_err(|_| {
        InviteError::refused(
            WS_DOOR_MACHINE_MISMATCH,
            "the outside door sent no valid machine proof",
        )
    })?;
    let proved = greeting
        .verify(line.machine(), &binding)
        .map_err(|r| InviteError::refused(r.word(), r.why()))?;
    if proved.challenge().vault != line.vault() {
        return Err(InviteError::refused(
            INVITE_WRONG_DOOR,
            "the outside door answered for another vault",
        ));
    }
    let signature = key
        .prove_invitee_sealed(proved.challenge(), &line.invitation(), proved.binding())
        .map_err(InviteError::key)?;
    finish_invitee_upgrade(tls, uri, key, line, signature, limit)
}

#[allow(clippy::too_many_arguments)]
fn finish_machine_join_upgrade<S: Read + Write>(
    stream: S,
    uri: &str,
    key: &OwnKey,
    line: &MachineLine,
    device: DeviceClass,
    challenge: &core_people::Challenge,
    channel_binding: Option<&[u8; 32]>,
    limit: Option<usize>,
) -> Result<(WebSocket<S>, PairingAnswer), MachineJoinError> {
    let (proof, answer) = key
        .prove_machine_join_channel(challenge, line.offer(), device, channel_binding)
        .map_err(MachineJoinError::key)?;
    let proof_json = serde_json::to_vec(&proof)
        .map_err(|e| MachineJoinError::transport(format!("failed to encode join proof: {e}")))?;
    let proof_hex = core_base::hex::encode(&proof_json);
    let mut request = uri
        .into_client_request()
        .map_err(|e| MachineJoinError::transport(format!("invalid outside door URI: {e}")))?;
    request.headers_mut().insert(
        MACHINE_JOIN_PROOF_HEADER,
        proof_hex
            .parse()
            .map_err(|_| MachineJoinError::transport("invalid machine join proof header"))?,
    );
    let config = WebSocketConfig::default()
        .max_frame_size(limit)
        .max_message_size(limit);
    let (socket, response) = match client_with_config(request, stream, Some(config)) {
        Ok(pair) => pair,
        Err(tungstenite::HandshakeError::Failure(Error::Http(resp)))
            if resp.status() == tungstenite::http::StatusCode::UNAUTHORIZED =>
        {
            if let Some(word) = resp
                .headers()
                .get(REFUSAL_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|w| !w.is_empty())
            {
                return Err(MachineJoinError::refused(
                    word,
                    "the outside door refused the machine join link",
                ));
            }
            return Err(MachineJoinError::refused(
                "people.bad_proof",
                "the outside door refused the machine join upgrade",
            ));
        }
        Err(err) => {
            return Err(MachineJoinError::transport(format!(
                "outside door upgrade failed: {err}"
            )));
        }
    };
    if response.headers().contains_key("Sec-WebSocket-Extensions") {
        return Err(MachineJoinError::transport(
            "unrequested WebSocket extension",
        ));
    }
    Ok((socket, answer))
}

fn upgrade_machine_join<S: Read + Write>(
    mut stream: S,
    uri: &str,
    key: &OwnKey,
    line: &MachineLine,
    device: DeviceClass,
    limit: Option<usize>,
) -> Result<(WebSocket<S>, PairingAnswer), MachineJoinError> {
    let mut challenge_line = Vec::new();
    BufReader::new(&mut stream)
        .take(4096)
        .read_until(b'\n', &mut challenge_line)
        .map_err(|e| MachineJoinError::transport(format!("failed to read door challenge: {e}")))?;
    if !challenge_line.ends_with(b"\n") {
        return Err(MachineJoinError::transport("incomplete door challenge"));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&challenge_line) {
        return Err(MachineJoinError::refused(refusal.word(), refusal.why()));
    }
    let challenge: core_people::Challenge = serde_json::from_slice(&challenge_line)
        .map_err(|_| MachineJoinError::transport("invalid door challenge"))?;
    if challenge.vault != Some(line.vault()) || challenge.machine != line.shown_on().0 {
        return Err(MachineJoinError::refused(
            MACHINE_WRONG_DOOR,
            "the outside door answered for another vault or machine",
        ));
    }
    finish_machine_join_upgrade(stream, uri, key, line, device, &challenge, None, limit)
}

/// Reads and verifies the sealed outside-door greeting for a joining machine against the
/// channel binding and the showing machine named in `line`.
pub(crate) fn read_sealed_machine_join_greeting<S: Read + Write>(
    tls: &mut SealedStream<S>,
    binding: &ChannelBinding,
    line: &MachineLine,
) -> Result<core_people::Challenge, MachineJoinError> {
    let mut greeting_line = Vec::new();
    tls.take(MAX_GREETING_BYTES as u64)
        .read_until(b'\n', &mut greeting_line)
        .map_err(|e| {
            MachineJoinError::transport(format!("failed to read sealed door greeting: {e}"))
        })?;
    if !greeting_line.ends_with(b"\n") {
        return Err(MachineJoinError::transport(
            "incomplete sealed door greeting",
        ));
    }
    if let Some(refusal) = WireRefusalLine::try_parse(&greeting_line) {
        return Err(MachineJoinError::refused(refusal.word(), refusal.why()));
    }
    let greeting: SealedGreeting = serde_json::from_slice(&greeting_line).map_err(|_| {
        MachineJoinError::refused(
            WS_DOOR_MACHINE_MISMATCH,
            "the outside door sent no valid machine proof",
        )
    })?;
    let proved = greeting
        .verify(line.shown_on().0, binding)
        .map_err(|r| MachineJoinError::refused(r.word(), r.why()))?;
    if proved.challenge().vault != Some(line.vault()) {
        return Err(MachineJoinError::refused(
            MACHINE_WRONG_DOOR,
            "the outside door answered for another vault",
        ));
    }
    Ok(proved.challenge().clone())
}

struct BeatState {
    config: sub::Beat,
    last_heard: Instant,
    next_beat: Instant,
    pending_ping: Option<u64>,
    next_ping_id: u64,
}

impl BeatState {
    fn new(config: sub::Beat) -> Self {
        let now = Instant::now();
        Self {
            config,
            last_heard: now,
            next_beat: now + config.every,
            pending_ping: None,
            next_ping_id: u64::MAX,
        }
    }

    fn record_heard(&mut self) {
        let now = Instant::now();
        self.last_heard = now;
        self.next_beat = now + self.config.every;
        self.pending_ping = None;
    }

    fn reset_after_silent(&mut self) {
        self.record_heard();
    }

    fn alloc_ping_id(&mut self) -> u64 {
        let id = self.next_ping_id;
        self.next_ping_id = self.next_ping_id.wrapping_sub(1);
        id
    }
}

/// The only reader and writer of the upgraded stream. Supports both blocking single-call helpers
/// and multiplexed in-flight RPCs + live subscriptions through [`Wire::start_call`],
/// [`Wire::open_sub`], [`Wire::close_sub`], and [`Wire::next`].
pub struct Wire<S = TcpStream> {
    socket: Option<WebSocket<S>>,
    actor: PublicKey,
    decoded_limit: Option<usize>,
    peer_decoders: Vec<String>,
    inbox: rpc::Inbox,
    subs: sub::Inbox,
    queued: VecDeque<sub::Event>,
    beat: Option<BeatState>,
}

impl<S: Read + Write> Wire<S> {
    pub fn open(stream: S, uri: &str, key: &OwnKey, decoded_limit: usize) -> io::Result<Self> {
        Self::open_with_beat(stream, uri, None, key, Some(decoded_limit), None)
    }

    /// Opens an authenticated WebSocket wire with an optional `Origin` header and an optional
    /// decoded envelope limit (`None` leaves reception uncapped).
    pub fn open_with_options(
        stream: S,
        uri: &str,
        origin: Option<&str>,
        key: &OwnKey,
        decoded_limit: Option<usize>,
    ) -> io::Result<Self> {
        Self::open_with_beat(stream, uri, origin, key, decoded_limit, None)
    }

    /// Opens an authenticated WebSocket wire with optional `Origin`, decoded limit, and
    /// holder-configured path silence detection ([`sub::Beat`]).
    pub fn open_with_beat(
        stream: S,
        uri: &str,
        origin: Option<&str>,
        key: &OwnKey,
        decoded_limit: Option<usize>,
        beat: Option<sub::Beat>,
    ) -> io::Result<Self> {
        let socket = upgrade(stream, uri, origin, key, decoded_limit)?;
        Self::finish_open(socket, key, decoded_limit, beat)
    }

    /// Opens an invitee-scoped WebSocket wire to the outside door for the one invitation carried by
    /// `line`, proved by `key` (which speaks for nobody yet). Refuses before sending the secret if
    /// the door's challenge names another vault or machine.
    fn finish_open(
        socket: WebSocket<S>,
        key: &OwnKey,
        decoded_limit: Option<usize>,
        beat: Option<sub::Beat>,
    ) -> io::Result<Self> {
        let mut wire = Self {
            socket: Some(socket),
            actor: key.public(),
            decoded_limit,
            peer_decoders: Vec::new(),
            inbox: rpc::Inbox::with_limit(decoded_limit),
            subs: sub::Inbox::with_limit(decoded_limit),
            queued: VecDeque::new(),
            beat: None,
        };
        wire.send(codec::hello()?)?;
        wire.peer_decoders = wire
            .receive()
            .and_then(codec::peer_hello)
            .map_err(|e| wire.fail(e))?;
        wire.beat = beat.map(BeatState::new);
        Ok(wire)
    }

    fn finish_open_invitee(
        socket: WebSocket<S>,
        key: &OwnKey,
        decoded_limit: Option<usize>,
    ) -> Result<Self, InviteError> {
        let mut wire = Self {
            socket: Some(socket),
            actor: key.public(),
            decoded_limit,
            peer_decoders: Vec::new(),
            inbox: rpc::Inbox::with_limit(decoded_limit),
            subs: sub::Inbox::with_limit(decoded_limit),
            queued: VecDeque::new(),
            beat: None,
        };
        wire.send(codec::hello().map_err(|e| InviteError::transport(e.to_string()))?)
            .map_err(|e| InviteError::transport(e.to_string()))?;
        wire.peer_decoders = wire.receive().and_then(codec::peer_hello).map_err(|e| {
            let err = wire.fail(e);
            InviteError::transport(err.to_string())
        })?;
        Ok(wire)
    }

    pub fn open_as_invitee(
        stream: S,
        uri: &str,
        key: &OwnKey,
        line: &InviteLine,
        decoded_limit: Option<usize>,
    ) -> Result<Self, InviteError> {
        let socket = upgrade_invitee(stream, uri, key, line, decoded_limit)?;
        Self::finish_open_invitee(socket, key, decoded_limit)
    }

    fn finish_open_machine_join(
        socket: WebSocket<S>,
        key: &OwnKey,
        decoded_limit: Option<usize>,
    ) -> Result<Self, MachineJoinError> {
        let mut wire = Self {
            socket: Some(socket),
            actor: key.public(),
            decoded_limit,
            peer_decoders: Vec::new(),
            inbox: rpc::Inbox::with_limit(decoded_limit),
            subs: sub::Inbox::with_limit(decoded_limit),
            queued: VecDeque::new(),
            beat: None,
        };
        wire.send(codec::hello().map_err(|e| MachineJoinError::transport(e.to_string()))?)
            .map_err(|e| MachineJoinError::transport(e.to_string()))?;
        wire.peer_decoders = wire.receive().and_then(codec::peer_hello).map_err(|e| {
            let err = wire.fail(e);
            MachineJoinError::transport(err.to_string())
        })?;
        Ok(wire)
    }

    /// Opens a plain (loopback or Unix) joining-machine WebSocket wire to the outside door for
    /// the one pairing link carried by `line`, proved by `key`.
    pub fn open_as_machine_join(
        stream: S,
        uri: &str,
        key: &OwnKey,
        line: &MachineLine,
        device: DeviceClass,
        decoded_limit: Option<usize>,
    ) -> Result<(Self, PairingAnswer), MachineJoinError> {
        let (socket, answer) = upgrade_machine_join(stream, uri, key, line, device, decoded_limit)?;
        let wire = Self::finish_open_machine_join(socket, key, decoded_limit)?;
        Ok((wire, answer))
    }

    /// Completes a joining-machine WebSocket upgrade over `stream` after the outside door's
    /// challenge has already been verified (used for sealed TLS joins wrapped in `MachineStream`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_as_machine_join_with_challenge(
        stream: S,
        uri: &str,
        key: &OwnKey,
        line: &MachineLine,
        device: DeviceClass,
        challenge: &core_people::Challenge,
        channel_binding: Option<&[u8; 32]>,
        decoded_limit: Option<usize>,
    ) -> Result<(Self, PairingAnswer), MachineJoinError> {
        let (socket, answer) = finish_machine_join_upgrade(
            stream,
            uri,
            key,
            line,
            device,
            challenge,
            channel_binding,
            decoded_limit,
        )?;
        let wire = Self::finish_open_machine_join(socket, key, decoded_limit)?;
        Ok((wire, answer))
    }

    pub fn peer_decoders(&self) -> &[String] {
        &self.peer_decoders
    }

    fn check_actor(&self, key: &OwnKey) -> io::Result<()> {
        if self.actor != key.public() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "different WebSocket actor",
            ));
        }
        Ok(())
    }

    /// Sends one application `ping` envelope and waits for the echoed `ping` payload.
    /// Any completed RPC or subscription events arriving in between are preserved for [`Wire::next`].
    pub fn ping(&mut self, id: u64, payload: &[u8]) -> io::Result<Vec<u8>> {
        self.send(Frame::whole("ping", id, payload.to_vec()))
            .map_err(|e| self.fail(e))?;
        loop {
            let frame = self.receive().map_err(|e| self.fail(e))?;
            if frame.kind == "ping" && frame.id == id {
                if let Some(beat) = &mut self.beat {
                    beat.record_heard();
                }
                return Ok(frame.payload);
            }
            if let Some(event) = self.dispatch_frame(frame).map_err(|e| self.fail(e))? {
                self.queued.push_back(event);
            }
        }
    }

    /// Starts an RPC call (`rpc.request`) without blocking for its answer, allowing multiple RPCs
    /// and subscriptions in flight concurrently on this `Wire` (with separate RPC and subscription
    /// ID spaces).
    pub fn start_call(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.check_actor(key)?;
        self.inbox.begin(id)?;
        self.send(Frame::whole("rpc.request", id, bytes.to_vec()))
            .map_err(|e| self.fail(e))
    }

    /// Opens a live subscription (`sub.open`) under subscription `id` (separate namespace from RPC
    /// call IDs). Answers arrive as [`sub::Event::Sub`] via [`Wire::next`].
    pub fn open_sub(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<()> {
        self.check_actor(key)?;
        self.subs.open(id)?;
        self.send(Frame::whole("sub.open", id, bytes.to_vec()))
            .map_err(|e| self.fail(e))
    }

    /// Starts a batched RPC call (+ optional inline subscriptions) (`rpc.batch`) without blocking
    /// for its answer. The completed `rpc.batch.response` arrives as `sub::Event::Rpc { id, line }`
    /// via [`Wire::next`], and can be decoded with [`batch::parse_batch_response`].
    pub fn start_call_batch(
        &mut self,
        key: &OwnKey,
        id: u64,
        req: &batch::RpcBatchRequest,
    ) -> io::Result<()> {
        self.check_actor(key)?;
        let total = req.total_items();
        if total == 0 || total > batch::MAX_WS_BATCH_ITEMS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "rpc.batch item count out of bounds",
            ));
        }
        let payload = serde_json::to_vec(req).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("rpc.batch failed to serialize: {e}"),
            )
        })?;
        if payload.len() > batch::MAX_WS_BATCH_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "rpc.batch exceeds maximum byte limit",
            ));
        }
        self.inbox.begin_batch(id)?;
        let mut opened = Vec::with_capacity(req.subscriptions.len());
        for sub in &req.subscriptions {
            if let Err(err) = self.subs.open(sub.id) {
                for oid in opened {
                    self.subs.rollback_open(oid);
                }
                self.inbox.cancel(id);
                return Err(err);
            }
            opened.push(sub.id);
        }
        self.send(Frame::whole("rpc.batch", id, payload))
            .map_err(|e| self.fail(e))
    }

    /// Sends ONE `rpc.batch` frame carrying ordered typed calls and optional live subscriptions,
    /// waiting for the matching `rpc.batch.response` in ONE roundtrip.
    pub fn call_batch(
        &mut self,
        key: &OwnKey,
        id: u64,
        req: &batch::RpcBatchRequest,
    ) -> io::Result<batch::RpcBatchResponse> {
        self.start_call_batch(key, id, req)?;
        let line = loop {
            let frame = self.receive().map_err(|e| self.fail(e))?;
            if let Some(event) = self.dispatch_frame(frame).map_err(|e| self.fail(e))? {
                match event {
                    sub::Event::Rpc { id: done_id, line } if done_id == id => break line,
                    other => self.queued.push_back(other),
                }
            }
        };
        let resp = match batch::parse_batch_response(&line) {
            Ok(resp) => resp,
            Err(err) => {
                // Top-level batch error: release locally registered subscription IDs cleanly.
                for sub in &req.subscriptions {
                    self.subs.rollback_open(sub.id);
                }
                return Err(err);
            }
        };
        if resp.aborted {
            for sub in &req.subscriptions {
                self.subs.rollback_open(sub.id);
            }
        } else {
            for snap in &resp.subscriptions {
                if !snap.open {
                    self.subs.rollback_open(snap.id);
                }
            }
        }
        Ok(resp)
    }

    /// Opens a batch of live subscriptions (`sub.open_batch`) in ONE WebSocket frame. Initial
    /// snapshots arrive as `sub::Event::Sub`, in order across one or more bounded frames.
    pub fn open_sub_batch(
        &mut self,
        key: &OwnKey,
        id: u64,
        subs: &[batch::SubBatchOpen],
    ) -> io::Result<()> {
        self.check_actor(key)?;
        if subs.is_empty() || subs.len() > batch::MAX_WS_BATCH_ITEMS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sub.open_batch item count out of bounds",
            ));
        }
        let payload = serde_json::to_vec(&batch::SubOpenBatchRequest {
            subscriptions: subs.to_vec(),
        })
        .map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("sub.open_batch failed to serialize: {e}"),
            )
        })?;
        if payload.len() > batch::MAX_WS_BATCH_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sub.open_batch exceeds maximum byte limit",
            ));
        }
        let mut opened = Vec::with_capacity(subs.len());
        for sub in subs {
            if let Err(err) = self.subs.open(sub.id) {
                for oid in opened {
                    self.subs.rollback_open(oid);
                }
                return Err(err);
            }
            opened.push(sub.id);
        }
        self.send(Frame::whole("sub.open_batch", id, payload))
            .map_err(|e| self.fail(e))
    }

    /// Closes a batch of active subscriptions (`sub.close_batch`) in ONE WebSocket frame.
    pub fn close_sub_batch(&mut self, id: u64, ids: &[u64]) -> io::Result<()> {
        if ids.len() > MAX_SUB_CLOSE_BATCH_IDS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "sub.close_batch item count out of bounds (maximum {MAX_SUB_CLOSE_BATCH_IDS})"
                ),
            ));
        }
        for &sub_id in ids {
            self.subs.close(sub_id);
        }
        self.queued
            .retain(|event| !matches!(event, sub::Event::Sub(update) if ids.contains(&update.id)));
        let payload = serde_json::to_vec(&batch::SubCloseBatchRequest { ids: ids.to_vec() })
            .map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("sub.close_batch failed to serialize: {e}"),
                )
            })?;
        self.send(Frame::whole("sub.close_batch", id, payload))
            .map_err(|e| self.fail(e))
    }

    /// Requests an immediate flush barrier (`sub.flush`) for all pending debounced subscriptions
    /// on this WebSocket connection.
    pub fn flush_subs(&mut self, id: u64) -> io::Result<()> {
        self.send(Frame::whole("sub.flush", id, Vec::new()))
            .map_err(|e| self.fail(e))
    }

    /// Executes the 15-operation cold room open (6 initial room reads + 9 live subscriptions with
    /// initial snapshots) in ONE single WebSocket roundtrip.
    pub fn open_room_cold(
        &mut self,
        key: &OwnKey,
        rpc_id: u64,
        plan: &batch::ColdRoomOpenBuilder,
    ) -> io::Result<batch::RpcBatchResponse> {
        let req = plan.build_ws();
        self.call_batch(key, rpc_id, &req)
    }

    /// Closes an active subscription (`sub.close`) so no further pushes are delivered for `id`.
    pub fn close_sub(&mut self, id: u64) -> io::Result<()> {
        self.subs.close(id);
        self.queued
            .retain(|event| !matches!(event, sub::Event::Sub(update) if update.id == id));
        self.send(Frame::whole("sub.close", id, Vec::new()))
            .map_err(|e| self.fail(e))
    }

    /// Return the whole response payload. A door refusal is an error, not a disconnect.
    pub fn call(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        rpc::answer(self.request(key, id, bytes)?)
    }

    /// Sends one `rpc.request` and returns the raw JSON-RPC reply bytes intact, including any
    /// structured refusal `error.data.word`.
    pub fn call_reply(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        self.request(key, id, bytes)
    }

    fn request(&mut self, key: &OwnKey, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        self.check_actor(key)?;
        self.inbox.begin(id)?;
        self.exchange(id, bytes).map_err(|e| self.fail(e))
    }

    fn exchange(&mut self, id: u64, bytes: &[u8]) -> io::Result<Vec<u8>> {
        self.send(Frame::whole("rpc.request", id, bytes.to_vec()))?;
        loop {
            let frame = self.receive()?;
            if let Some(event) = self.dispatch_frame(frame)? {
                match event {
                    sub::Event::Rpc { id: done_id, line } if done_id == id => return Ok(line),
                    other => self.queued.push_back(other),
                }
            }
        }
    }

    /// Like the Unix raw call, a lost reply is not evidence that the act did not commit.
    pub fn raw_call(
        &mut self,
        key: &OwnKey,
        id: u64,
        call_name: &str,
        bytes: &[u8],
    ) -> io::Result<RawAnswer> {
        if call_name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty call name",
            ));
        }
        match self.request(key, id, bytes) {
            Ok(line) => rpc::reached(line).map_err(|e| self.fail(e)),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::NotConnected
                ) =>
            {
                Ok(RawAnswer::NotReached {
                    call: call_name.to_owned(),
                })
            }
            Err(e) => Err(e),
        }
    }

    fn dispatch_frame(&mut self, frame: Frame) -> io::Result<Option<sub::Event>> {
        if let Some(beat) = &mut self.beat {
            beat.record_heard();
        }
        match frame.kind.as_str() {
            "rpc.response" => Ok(self
                .inbox
                .accept(frame)?
                .map(|(id, line)| sub::Event::Rpc { id, line })),
            "rpc.batch.response" => Ok(self
                .inbox
                .accept_batch(frame)?
                .map(|(id, line)| sub::Event::Rpc { id, line })),
            "sub.data" => Ok(self.subs.accept(frame)?.map(sub::Event::Sub)),
            "sub.batch" => {
                // Queue the entire frame together. A synchronous RPC or ping may be waiting;
                // returning just the first update to that waiter would put it behind the rest.
                let updates = self.subs.accept_batch(frame)?;
                self.queued.extend(updates.into_iter().map(sub::Event::Sub));
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn send(&mut self, frame: Frame) -> io::Result<()> {
        let socket = self.socket.as_mut().ok_or_else(disconnected)?;
        socket
            .send(Message::binary(frame.encode()?))
            .map_err(wire_error)
    }

    fn receive(&mut self) -> io::Result<Frame> {
        let socket = self.socket.as_mut().ok_or_else(disconnected)?;
        // A batch may be a single WebSocket message even when its individual answers
        // have a smaller limit. Keep the normal envelope limit for every other kind.
        let allow_batch = self.subs.expects_updates()
            && self
                .decoded_limit
                .is_some_and(|n| n < sub::MAX_SUB_BATCH_FRAME);
        if allow_batch && socket.get_config().max_message_size != Some(sub::MAX_SUB_BATCH_FRAME) {
            socket.set_config(|config| {
                config.max_message_size = Some(sub::MAX_SUB_BATCH_FRAME);
                config.max_frame_size = Some(sub::MAX_SUB_BATCH_FRAME);
            });
        }
        loop {
            match socket.read().map_err(wire_error)? {
                Message::Binary(bytes) => {
                    // The peer may send what our own hello offered, whatever it reads itself.
                    let decoders = codec::decoders();
                    let decoded = codec::decode_with_limit(&bytes, &decoders, self.decoded_limit);
                    // For a compressed message the kind isn't visible until after decoding.
                    if allow_batch
                        && decoded.is_err()
                        && let Ok(frame) = codec::decode_with_limit(
                            &bytes,
                            &decoders,
                            Some(sub::MAX_SUB_BATCH_FRAME),
                        )
                        && frame.kind == "sub.batch"
                    {
                        return Ok(frame);
                    }
                    return decoded;
                }
                Message::Ping(_) | Message::Pong(_) => {
                    if let Some(beat) = &mut self.beat {
                        beat.record_heard();
                    }
                    continue;
                }
                Message::Close(_) => {
                    // Tungstenite queued the matching close when it read the peer's.
                    let _ = socket.flush();
                    return Err(disconnected());
                }
                _ => return Err(invalid("expected a binary WebSocket message")),
            }
        }
    }

    fn fail(&mut self, error: io::Error) -> io::Error {
        self.inbox.closed();
        self.subs.closed();
        self.queued.clear();
        if error.kind() == io::ErrorKind::InvalidData {
            let _ = self.finish(CloseCode::Protocol);
        } else {
            self.socket = None;
        }
        error
    }

    fn finish(&mut self, code: CloseCode) -> io::Result<()> {
        if let Some(mut socket) = self.socket.take() {
            // WebSocket::close queues the close frame and flushes it before returning.
            socket
                .close(Some(CloseFrame {
                    code,
                    reason: "".into(),
                }))
                .map_err(wire_error)?;
        }
        Ok(())
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.inbox.closed();
        self.subs.closed();
        self.queued.clear();
        self.finish(CloseCode::Normal)
    }
}

impl<S: Read + Write> Wire<SealedStream<S>> {
    /// Opens a sealed TLS 1.3 WebSocket wire over `stream`, proving the door's signing key against
    /// `expected_machine` over this channel's RFC 9266 binding before sending any caller proof.
    pub fn open_sealed(
        stream: S,
        uri: &str,
        expected_machine: Id,
        key: &OwnKey,
        decoded_limit: Option<usize>,
    ) -> io::Result<Self> {
        Self::open_sealed_with_beat(
            stream,
            uri,
            None,
            expected_machine,
            key,
            decoded_limit,
            None,
        )
    }

    /// Like [`Wire::open_sealed`], with optional `Origin` header and holder-configured silence
    /// detection (`beat`).
    pub fn open_sealed_with_beat(
        stream: S,
        uri: &str,
        origin: Option<&str>,
        expected_machine: Id,
        key: &OwnKey,
        decoded_limit: Option<usize>,
        beat: Option<sub::Beat>,
    ) -> io::Result<Self> {
        let (tls, binding) = SealedStream::connect(stream)?;
        Self::open_sealed_stream(
            tls,
            binding,
            uri,
            origin,
            expected_machine,
            key,
            decoded_limit,
            beat,
        )
    }

    /// Completes a sealed standing-caller upgrade over an already-handshaked [`SealedStream`].
    #[allow(clippy::too_many_arguments)]
    pub fn open_sealed_stream(
        tls: SealedStream<S>,
        binding: ChannelBinding,
        uri: &str,
        origin: Option<&str>,
        expected_machine: Id,
        key: &OwnKey,
        decoded_limit: Option<usize>,
        beat: Option<sub::Beat>,
    ) -> io::Result<Self> {
        let socket = upgrade_sealed_stream(
            tls,
            binding,
            uri,
            origin,
            expected_machine,
            key,
            decoded_limit,
        )?;
        Self::finish_open(socket, key, decoded_limit, beat)
    }

    /// Opens a sealed TLS 1.3 invitee-scoped WebSocket wire over `stream`, verifying the door's
    /// machine signing key against `line.machine()` over this channel's binding BEFORE sending the
    /// invitation secret or invitee proof.
    pub fn open_as_invitee_sealed(
        stream: S,
        uri: &str,
        key: &OwnKey,
        line: &InviteLine,
        decoded_limit: Option<usize>,
    ) -> Result<Self, InviteError> {
        let (tls, binding) = SealedStream::connect(stream).map_err(|e| {
            InviteError::transport(format!("outside door TLS handshake failed: {e}"))
        })?;
        Self::open_as_invitee_sealed_stream(tls, binding, uri, key, line, decoded_limit)
    }

    /// Completes a sealed invitee upgrade over an already-handshaked [`SealedStream`].
    pub fn open_as_invitee_sealed_stream(
        tls: SealedStream<S>,
        binding: ChannelBinding,
        uri: &str,
        key: &OwnKey,
        line: &InviteLine,
        decoded_limit: Option<usize>,
    ) -> Result<Self, InviteError> {
        let socket = upgrade_invitee_sealed_stream(tls, binding, uri, key, line, decoded_limit)?;
        Self::finish_open_invitee(socket, key, decoded_limit)
    }

    /// Completes a sealed joining-machine upgrade over an already-handshaked [`SealedStream`].
    pub fn open_as_machine_join_sealed_stream(
        mut tls: SealedStream<S>,
        binding: ChannelBinding,
        uri: &str,
        key: &OwnKey,
        line: &MachineLine,
        device: DeviceClass,
        decoded_limit: Option<usize>,
    ) -> Result<(Self, PairingAnswer), MachineJoinError> {
        let challenge = read_sealed_machine_join_greeting(&mut tls, &binding, line)?;
        Self::open_as_machine_join_with_challenge(
            tls,
            uri,
            key,
            line,
            device,
            &challenge,
            Some(binding.as_bytes()),
            decoded_limit,
        )
    }
}

impl Wire<SealedStream<TcpStream>> {
    /// Connects TCP to `addr` with TLS 1.3 (`ClientHello` prepared before TCP connect), verifies
    /// the door's machine signing key against `expected_machine`, and opens an authenticated wire.
    #[allow(clippy::too_many_arguments)]
    pub fn connect_sealed_with_beat(
        addr: &str,
        timeout: Option<Duration>,
        uri: &str,
        origin: Option<&str>,
        expected_machine: Id,
        key: &OwnKey,
        decoded_limit: Option<usize>,
        beat: Option<sub::Beat>,
    ) -> io::Result<Self> {
        let (tls, binding) = SealedStream::connect_tcp(addr, timeout)?;
        Self::open_sealed_stream(
            tls,
            binding,
            uri,
            origin,
            expected_machine,
            key,
            decoded_limit,
            beat,
        )
    }
}

impl<S: TimeoutStream> Wire<S> {
    /// Waits for and returns the next completed event ([`sub::Event::Rpc`], [`sub::Event::Sub`],
    /// or [`sub::Event::Silent`] when the holder-configured [`sub::Beat`] threshold elapses with
    /// no reply from the peer), preserving exact wire arrival order.
    pub fn next(&mut self) -> io::Result<sub::Event> {
        match self.poll_next(None)? {
            Some(event) => Ok(event),
            None => Err(disconnected()),
        }
    }

    /// Like [`Wire::next`], returning `Ok(None)` if `wait` elapses with no event while the path
    /// stays alive. Still sends [`sub::Beat`] pings and returns `Ok(Some(Event::Silent))` if the
    /// path goes silent before `wait` expires.
    pub fn next_timeout(&mut self, wait: Duration) -> io::Result<Option<sub::Event>> {
        self.poll_next(Some(Instant::now() + wait))
    }

    fn poll_next(&mut self, deadline: Option<Instant>) -> io::Result<Option<sub::Event>> {
        if let Some(event) = self.queued.pop_front() {
            return Ok(Some(event));
        }
        let saved_timeout = self
            .socket
            .as_ref()
            .ok_or_else(disconnected)?
            .get_ref()
            .read_timeout()?;
        let outcome = self.poll_next_inner(deadline, saved_timeout);
        if let Some(socket) = self.socket.as_ref() {
            let _ = socket.get_ref().set_read_timeout(saved_timeout);
        }
        outcome
    }

    fn poll_next_inner(
        &mut self,
        deadline: Option<Instant>,
        saved_timeout: Option<Duration>,
    ) -> io::Result<Option<sub::Event>> {
        loop {
            let now = Instant::now();

            // Drive holder-configured beat probes and silence check before blocking on read.
            let mut beat_slice: Option<Duration> = None;
            let mut send_ping_id: Option<u64> = None;
            if let Some(beat) = &mut self.beat {
                if beat.pending_ping.is_none() && now >= beat.next_beat {
                    let id = beat.alloc_ping_id();
                    beat.pending_ping = Some(id);
                    // If the caller returned to `next()` late, give a live peer at least one
                    // bounded grace window to answer the fresh ping without shifting the exact
                    // `silent_after` deadline during continuous polling.
                    let grace = beat
                        .config
                        .every
                        .min(beat.config.silent_after.saturating_sub(beat.config.every));
                    if beat.last_heard + beat.config.silent_after < now + grace {
                        let keep = beat.config.silent_after.saturating_sub(grace);
                        beat.last_heard = now.checked_sub(keep).unwrap_or(now);
                    }
                    send_ping_id = Some(id);
                }
                let silent_at = beat.last_heard + beat.config.silent_after;
                if beat.pending_ping.is_some() && now >= silent_at {
                    beat.reset_after_silent();
                    return Ok(Some(sub::Event::Silent));
                }
                let until_silent = silent_at.saturating_duration_since(now);
                let next_wake = if beat.pending_ping.is_none() {
                    until_silent.min(beat.next_beat.saturating_duration_since(now))
                } else {
                    until_silent
                };
                beat_slice = Some(next_wake.max(Duration::from_millis(1)));
            }

            if let Some(ping_id) = send_ping_id {
                self.send(Frame::whole("ping", ping_id, Vec::new()))
                    .map_err(|e| self.fail(e))?;
            }

            let wait_slice = if let Some(end) = deadline {
                if now >= end {
                    return Ok(None);
                }
                Some(
                    end.saturating_duration_since(now)
                        .max(Duration::from_millis(1)),
                )
            } else {
                None
            };

            let slice = match (beat_slice, wait_slice) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => saved_timeout,
            };
            let has_internal_timeout = beat_slice.is_some() || wait_slice.is_some();

            self.socket
                .as_ref()
                .ok_or_else(disconnected)?
                .get_ref()
                .set_read_timeout(slice)?;

            match self.receive() {
                Ok(frame) => {
                    let event = self.dispatch_frame(frame).map_err(|e| self.fail(e))?;
                    if let Some(event) = event.or_else(|| self.queued.pop_front()) {
                        return Ok(Some(event));
                    }
                }
                Err(err) if has_internal_timeout && is_timeout_error(&err) => {
                    continue;
                }
                Err(err) => return Err(self.fail(err)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_people::Challenge;
    use std::net::TcpListener;
    use std::thread;
    use tungstenite::accept_hdr;
    use tungstenite::handshake::server::Request;

    fn loopback_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        for s in [&client, &server] {
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        }
        (client, server)
    }

    fn handshake_peer(mut server: TcpStream, key: PublicKey) -> WebSocket<TcpStream> {
        let challenge = Challenge {
            vault: None,
            machine: key.id(),
            nonce: crate::fresh_bytes(),
            at: Default::default(),
        };
        writeln!(server, "{}", serde_json::to_string(&challenge).unwrap()).unwrap();
        let mut ws = accept_hdr(server, |_req: &Request, resp| Ok(resp)).unwrap();
        let Message::Binary(hello_in) = ws.read().unwrap() else {
            panic!("expected client hello");
        };
        let hello_frame = Frame::decode(&hello_in).unwrap();
        assert_eq!(hello_frame.kind, "hello");
        ws.send(Message::binary(
            Frame::whole("hello", 0, vec![0x90]).encode().unwrap(),
        ))
        .unwrap();
        ws
    }

    #[test]
    fn ws_sub_batch_respects_per_item_limit_and_close_sub_batch_never_drops_conn() {
        let own = OwnKey::in_memory();
        let key = own.public();
        let (client, server) = loopback_pair();
        let peer = thread::spawn(move || {
            let mut ws = handshake_peer(server, key);
            let read = |ws: &mut WebSocket<TcpStream>| {
                let Message::Binary(bytes) = ws.read().unwrap() else {
                    panic!("expected a binary frame");
                };
                Frame::decode(&bytes).unwrap()
            };
            assert_eq!(read(&mut ws).kind, "sub.open_batch");
            // The same two answers arrive first whole and then across two parts. Neither
            // their total nor the outer envelope is a single subscription's answer.
            for commit in [1, 2] {
                let item = |id: u64| {
                    serde_json::json!({"id":id, "data":{
                        "jsonrpc":"2.0", "id":1, "commit":commit,
                        "result":{"text":"x".repeat(600 * 1024)}
                    }})
                };
                let batch = serde_json::json!({"jsonrpc":"2.0", "items":[item(1), item(2)]});
                let bytes = serde_json::to_vec(&batch).unwrap();
                let size = if commit == 1 { bytes.len() } else { 700 * 1024 };
                for (seq, chunk) in bytes.chunks(size).enumerate() {
                    let frame = Frame {
                        kind: "sub.batch".into(),
                        id: commit,
                        seq: seq as u64,
                        last: Some((seq + 1) * size >= bytes.len()),
                        payload: chunk.to_vec(),
                    };
                    ws.send(Message::binary(frame.encode().unwrap())).unwrap();
                }
            }
            let close = read(&mut ws);
            assert_eq!((close.kind.as_str(), close.id), ("sub.close_batch", 3));
            let ping = read(&mut ws);
            assert_eq!(ping.kind, "ping");
            ws.send(Message::binary(ping.encode().unwrap())).unwrap();
        });
        let mut wire = Wire::open(client, "ws://localhost/door", &own, 1 << 20).unwrap();
        let opens =
            [1, 2].map(|id| batch::SubBatchOpen::new(id, "read", serde_json::json!({}), None));
        wire.open_sub_batch(&own, 1, &opens).unwrap();
        let ids: Vec<u64> = (1..=257).collect();
        for expected in [(1, 1), (2, 1), (1, 2), (2, 2)] {
            let sub::Event::Sub(update) = wire.next().unwrap() else {
                panic!("missing subscription update");
            };
            assert_eq!((update.id, update.commit), expected);
            if expected == (1, 1) {
                let err = wire.close_sub_batch(2, &ids).unwrap_err();
                assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
                assert!(err.to_string().contains("sub.close_batch"));
            }
        }
        wire.close_sub_batch(3, &ids[..256]).unwrap();
        assert_eq!(wire.ping(4, b"alive").unwrap(), b"alive");
        peer.join().unwrap();
    }

    #[test]
    fn holder_configured_beat_stays_quiet_when_peer_echoes_and_fires_when_silent() {
        let dir = tempfile::tempdir().unwrap();
        let own = OwnKey::make(dir.path()).unwrap();
        let key = own.public();

        // 1. Live peer echoing ping: idle longer than 2x silent_after must NOT fire Silent.
        {
            let (client, server) = loopback_pair();
            let peer = thread::spawn(move || {
                let mut ws = handshake_peer(server, key);
                loop {
                    match ws.read() {
                        Ok(Message::Binary(bytes)) => {
                            let frame = Frame::decode(&bytes).unwrap();
                            if frame.kind == "ping" {
                                ws.send(Message::binary(frame.encode().unwrap())).unwrap();
                            }
                        }
                        Ok(Message::Close(_)) | Err(_) => break,
                        _ => {}
                    }
                }
            });
            let beat =
                sub::Beat::with_interval(Duration::from_millis(200), Duration::from_millis(50))
                    .unwrap();
            let mut wire =
                Wire::open_with_beat(client, "ws://localhost/door", None, &own, None, Some(beat))
                    .unwrap();
            let idle = wire.next_timeout(Duration::from_millis(450)).unwrap();
            assert_eq!(idle, None, "live peer answering pings must not fire Silent");
            wire.close().unwrap();
            peer.join().unwrap();
        }

        // 2. Silent peer ignoring ping: fires Event::Silent at the holder-configured threshold.
        for threshold_ms in [150u64, 420u64] {
            let (client, server) = loopback_pair();
            let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
            let peer = thread::spawn(move || {
                let _ws = handshake_peer(server, key);
                // Stay open and completely silent until the client finishes.
                let _ = done_rx.recv();
            });
            let threshold = Duration::from_millis(threshold_ms);
            let beat = sub::Beat::new(threshold).unwrap();
            let mut wire =
                Wire::open_with_beat(client, "ws://localhost/door", None, &own, None, Some(beat))
                    .unwrap();
            let began = Instant::now();
            let event = wire.next().unwrap();
            let elapsed = began.elapsed();
            assert_eq!(event, sub::Event::Silent);
            assert!(
                elapsed >= threshold.saturating_sub(Duration::from_millis(25)),
                "fired too early for {threshold_ms}ms: {elapsed:?}"
            );
            assert!(
                elapsed < threshold + Duration::from_secs(2),
                "fired too late for {threshold_ms}ms: {elapsed:?}"
            );
            let _ = done_tx.send(());
            let _ = wire.close();
            peer.join().unwrap();
        }
    }
}
