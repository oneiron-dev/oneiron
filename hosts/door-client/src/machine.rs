//! One-line machine pairing tokens and joining a vault as a machine over the outside WebSocket door.
//!
//! A machine pairing line has the form `oneiron-machine-1-<hex>`, where `<hex>` is lowercase hex
//! of `postcard(payload) || tag4`:
//! - `payload`: version `1`, optional reachable outside-door address (`machine.ws_address`), and
//!   the link's [`ChallengeBoundPin`] offer (everything `pair answer` needs);
//! - `tag4`: first four digest bytes of a keyed BLAKE3 integrity tag over the encoded payload.
//!
//! Its alphabet is strictly `[a-z0-9-]`: a single token with no whitespace, no URL scheme and no
//! Markdown punctuation, so it survives chat messages, shell commands and cloud metadata whole.
//! Only the host program and this client parse its parts. The link's challenge bytes never appear
//! in `Debug` output or error strings.

use crate::OwnKey;
use crate::ws::{SealedStream, TimeoutStream, Wire, read_sealed_machine_join_greeting};
use core_base::fingerprint::{Id, Purpose};
use core_machine::pairing::{ChallengeBoundPin, PairingAnswer, PairingLinkId};
use core_machine::{DeviceClass, MachineId};
use core_secret::{PublicKey, Signature};
use core_vault::VaultId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::error::Error;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

/// Prefix of every version-1 one-line machine pairing token.
pub const MACHINE_LINE_PREFIX: &str = "oneiron-machine-1-";

/// Refusal word when no reachable outside-door address is known (in `machine.show_link` and on join).
pub const MACHINE_ADDRESS_MISSING: &str = "host.machine_address_missing";

/// Refusal word when a machine pairing line cannot be read, parsed, or fails its integrity check.
pub const MACHINE_LINE_UNREADABLE: &str = "host.machine_line_unreadable";

/// Refusal word when the outside door answered a challenge for another vault.
pub const MACHINE_WRONG_DOOR: &str = "host.machine_wrong_door";

/// Refusal word when a `wss://` address is requested before the outside door serves TLS.
pub const MACHINE_TLS_UNSUPPORTED: &str = "host.machine_tls_unsupported";

/// Status word when the showing machine cannot sign `machine.redeem` itself and holds the box's
/// pairing answer for one press of an Owner.
pub const MACHINE_JOIN_WAITING: &str = "host.machine_join_waiting";

/// HTTP upgrade header carrying a hex-encoded JSON [`MachineJoinProof`].
pub const MACHINE_JOIN_PROOF_HEADER: &str = "X-Oneiron-Machine-Join-Proof";

/// Signing purpose proving live possession of the joining box's key over the outside door's
/// challenge and the pairing link id on a plain channel.
pub const PURPOSE_MACHINE_JOIN_PROOF: Purpose = Purpose::new("host.machine_join_proof");

/// Signing purpose proving live possession of the joining box's key over the outside door's
/// challenge, pairing link id, and TLS 1.3 RFC 9266 channel binding on a sealed channel.
pub const PURPOSE_SEALED_MACHINE_JOIN_PROOF: Purpose =
    Purpose::new("host.sealed_machine_join_proof");

const MACHINE_LINE_VERSION: u8 = 1;
const TAG_LEN: usize = 4;
const JOIN_IO_TIMEOUT: Duration = Duration::from_secs(30);
const PURPOSE_MACHINE_LINE_CHECK: Purpose = Purpose::new("host.machine_line.check");

#[derive(Serialize, Deserialize)]
struct LinePayload {
    version: u8,
    address: Option<String>,
    offer: ChallengeBoundPin,
}

/// A parsed one-line machine pairing token carrying the outside door's optional address and the
/// link's [`ChallengeBoundPin`] offer.
#[derive(Clone, PartialEq, Eq)]
pub struct MachineLine {
    address: Option<String>,
    offer: ChallengeBoundPin,
}

impl fmt::Debug for MachineLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MachineLine")
            .field("has_address", &self.address.is_some())
            .field("link", &self.offer.link)
            .field("vault", &self.offer.pin.vault)
            .field("shown_on", &self.offer.shown_on)
            .field("challenge", &"[hidden]")
            .finish()
    }
}

impl MachineLine {
    /// Constructs a machine pairing line from its optional reachable outside-door address and
    /// `machine.show_link`'s [`ChallengeBoundPin`]. Empty or whitespace-only `address` is `None`.
    pub fn new(address: Option<String>, offer: ChallengeBoundPin) -> Self {
        let address = address
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty());
        Self { address, offer }
    }

    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    pub fn offer(&self) -> &ChallengeBoundPin {
        &self.offer
    }

    pub fn link(&self) -> PairingLinkId {
        self.offer.link
    }

    pub fn vault(&self) -> VaultId {
        self.offer.pin.vault
    }

    pub fn shown_on(&self) -> MachineId {
        self.offer.shown_on
    }

    /// Encodes this pairing link as one chat-safe ASCII line (`oneiron-machine-1-<hex>`).
    pub fn encode(&self) -> String {
        let payload = LinePayload {
            version: MACHINE_LINE_VERSION,
            address: self.address.clone(),
            offer: self.offer.clone(),
        };
        let mut bytes =
            Zeroizing::new(postcard::to_allocvec(&payload).expect("machine line encodes"));
        let tag = integrity_tag(&bytes);
        bytes.extend_from_slice(&tag);
        let mut out = String::with_capacity(MACHINE_LINE_PREFIX.len() + bytes.len() * 2);
        out.push_str(MACHINE_LINE_PREFIX);
        core_base::hex::encode_into(&bytes, &mut out);
        out
    }

    /// Parses one machine pairing line. Refuses any malformed, truncated, corrupted, or
    /// unknown-version text with [`MACHINE_LINE_UNREADABLE`], never reflecting the input text in
    /// the error.
    pub fn parse(text: &str) -> Result<Self, MachineJoinError> {
        let unreadable =
            || MachineJoinError::refused(MACHINE_LINE_UNREADABLE, "the machine line does not read");
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(unreadable());
        }
        let hex_part = trimmed
            .strip_prefix(MACHINE_LINE_PREFIX)
            .ok_or_else(unreadable)?;
        if hex_part.is_empty() || !core_base::hex::is_lower_hex(hex_part, None) {
            return Err(unreadable());
        }
        let raw = Zeroizing::new(core_base::hex::decode_vec(hex_part).ok_or_else(unreadable)?);
        if raw.len() <= TAG_LEN {
            return Err(unreadable());
        }
        let (body, tag) = raw.split_at(raw.len() - TAG_LEN);
        if tag != integrity_tag(body) {
            return Err(unreadable());
        }
        let (mut payload, rest) =
            postcard::take_from_bytes::<LinePayload>(body).map_err(|_| unreadable())?;
        if !rest.is_empty() || payload.version != MACHINE_LINE_VERSION {
            payload.offer.challenge.zeroize();
            return Err(unreadable());
        }
        if let Some(addr) = &payload.address
            && (addr.trim().is_empty()
                || addr != addr.trim()
                || addr.chars().any(|c| c.is_whitespace() || c.is_control()))
        {
            payload.offer.challenge.zeroize();
            return Err(unreadable());
        }
        Ok(Self {
            address: payload.address,
            offer: payload.offer,
        })
    }
}

fn integrity_tag(body: &[u8]) -> [u8; TAG_LEN] {
    let stored = Id::of_secret(PURPOSE_MACHINE_LINE_CHECK, &[body]).to_stored();
    let mut tag = [0u8; TAG_LEN];
    tag.copy_from_slice(&stored[1..1 + TAG_LEN]);
    tag
}

/// Message signed under [`PURPOSE_MACHINE_JOIN_PROOF`] binding a joining box's live key proof to
/// the outside door's one-shot challenge and the pairing link id.
pub fn machine_join_challenge_message(
    challenge: &core_people::Challenge,
    link: &PairingLinkId,
) -> Vec<u8> {
    postcard::to_allocvec(&("host.machine_join", challenge, link))
        .expect("machine join challenge message encodes")
}

/// Canonical bytes signed under [`PURPOSE_SEALED_MACHINE_JOIN_PROOF`] on a sealed TLS 1.3 channel.
pub fn sealed_machine_join_challenge_message(
    challenge: &core_people::Challenge,
    link: &PairingLinkId,
    channel_binding: &[u8; 32],
) -> Vec<u8> {
    postcard::to_allocvec(&("host.sealed_machine_join", challenge, link, channel_binding))
        .expect("sealed machine join challenge message encodes")
}

/// Pre-upgrade proof sent by a joining box on `X-Oneiron-Machine-Join-Proof`.
#[derive(Clone, Serialize, Deserialize)]
pub struct MachineJoinProof {
    pub link: PairingLinkId,
    pub key: PublicKey,
    pub challenge_signature: Signature,
    pub device: DeviceClass,
    pub possession: Signature,
}

impl fmt::Debug for MachineJoinProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MachineJoinProof")
            .field("link", &self.link)
            .field("key", &self.key)
            .field("device", &self.device)
            .finish()
    }
}

/// Structured error returned by [`MachineLine::parse`], [`Wire::open_as_machine_join`], and
/// machine join RPC submission. Never carries raw pairing lines or link challenge bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineJoinError {
    word: String,
    why: String,
    transport: bool,
}

impl MachineJoinError {
    pub fn refused(word: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            word: word.into(),
            why: why.into(),
            transport: false,
        }
    }

    pub fn transport(why: impl Into<String>) -> Self {
        Self {
            word: "host.door".to_owned(),
            why: why.into(),
            transport: true,
        }
    }

    pub fn key(why: impl Into<String>) -> Self {
        let why = why.into();
        let word = why
            .split_once(':')
            .map(|(head, _)| head.trim())
            .filter(|head| head.starts_with("host."))
            .unwrap_or("host.key_folder")
            .to_owned();
        Self {
            word,
            why,
            transport: false,
        }
    }

    pub fn word(&self) -> &str {
        &self.word
    }

    pub fn why(&self) -> &str {
        &self.why
    }

    /// True when the error happened on the wire (e.g. a lost reply where the redeem may already
    /// have landed on the showing machine), rather than an explicit refusal.
    pub fn is_transport(&self) -> bool {
        self.transport
    }
}

impl fmt::Display for MachineJoinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.word, self.why)
    }
}

impl Error for MachineJoinError {}

/// Outcome returned by the showing machine on a joining-machine `machine.redeem` RPC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineJoinRedeemResult {
    Done {
        machine: MachineId,
        vault: VaultId,
        admitted_on: MachineId,
        peer_door: Option<String>,
        already_paired: bool,
    },
    Waiting {
        word: String,
        why: String,
        link: PairingLinkId,
        machine: MachineId,
        vault: VaultId,
        admitted_on: MachineId,
    },
}

/// Transport stream connecting a joining box to the showing machine's outside WebSocket door.
pub enum MachineStream {
    Sealed(Box<SealedStream<TcpStream>>),
    Tcp(TcpStream),
    Unix(UnixStream),
}

impl Read for MachineStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            MachineStream::Sealed(s) => s.read(buf),
            MachineStream::Tcp(s) => s.read(buf),
            MachineStream::Unix(s) => s.read(buf),
        }
    }
}

impl Write for MachineStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            MachineStream::Sealed(s) => s.write(buf),
            MachineStream::Tcp(s) => s.write(buf),
            MachineStream::Unix(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            MachineStream::Sealed(s) => s.flush(),
            MachineStream::Tcp(s) => s.flush(),
            MachineStream::Unix(s) => s.flush(),
        }
    }
}

impl TimeoutStream for MachineStream {
    fn read_timeout(&self) -> io::Result<Option<Duration>> {
        match self {
            MachineStream::Sealed(s) => s.read_timeout(),
            MachineStream::Tcp(s) => s.read_timeout(),
            MachineStream::Unix(s) => s.read_timeout(),
        }
    }

    fn set_read_timeout(&self, dur: Option<Duration>) -> io::Result<()> {
        match self {
            MachineStream::Sealed(s) => s.set_read_timeout(dur),
            MachineStream::Tcp(s) => s.set_read_timeout(dur),
            MachineStream::Unix(s) => s.set_read_timeout(dur),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum MachineDoorTarget {
    Tcp {
        connect: String,
        uri: String,
        sealed: bool,
    },
    Unix {
        path: PathBuf,
        uri: String,
    },
}

pub fn parse_machine_door_address(raw: &str) -> Result<MachineDoorTarget, MachineJoinError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MachineJoinError::refused(
            MACHINE_ADDRESS_MISSING,
            "no outside door address in the machine line or beside it",
        ));
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(MachineJoinError::refused(
            MACHINE_LINE_UNREADABLE,
            "the outside door address contains whitespace or control characters",
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("wss://") {
        let (authority, path) = match rest.find('/') {
            Some(pos) => (&rest[..pos], &rest[pos..]),
            None => (rest, ""),
        };
        if authority.is_empty() {
            return Err(MachineJoinError::refused(
                MACHINE_LINE_UNREADABLE,
                "the outside door address names no host",
            ));
        }
        let uri = if path.is_empty() {
            format!("wss://{authority}/door")
        } else {
            trimmed.to_owned()
        };
        return Ok(MachineDoorTarget::Tcp {
            connect: authority.to_owned(),
            uri,
            sealed: true,
        });
    }
    if let Some(rest) = trimmed.strip_prefix("ws://") {
        let (authority, path) = match rest.find('/') {
            Some(pos) => (&rest[..pos], &rest[pos..]),
            None => (rest, ""),
        };
        if authority.is_empty() {
            return Err(MachineJoinError::refused(
                MACHINE_LINE_UNREADABLE,
                "the outside door address names no host",
            ));
        }
        let uri = if path.is_empty() {
            format!("ws://{authority}/door")
        } else {
            trimmed.to_owned()
        };
        return Ok(MachineDoorTarget::Tcp {
            connect: authority.to_owned(),
            uri,
            sealed: false,
        });
    }
    if let Some(path) = trimmed.strip_prefix("unix:") {
        if path.is_empty() {
            return Err(MachineJoinError::refused(
                MACHINE_LINE_UNREADABLE,
                "empty Unix socket address for outside door",
            ));
        }
        return Ok(MachineDoorTarget::Unix {
            path: PathBuf::from(path),
            uri: "ws://localhost/door".to_owned(),
        });
    }
    if trimmed.contains("://") {
        return Err(MachineJoinError::refused(
            MACHINE_LINE_UNREADABLE,
            "unsupported scheme in outside door address",
        ));
    }
    Ok(MachineDoorTarget::Tcp {
        connect: trimmed.to_owned(),
        uri: format!("wss://{trimmed}/door"),
        sealed: true,
    })
}

/// Resolves the target address from `address_beside` or `parsed.address()` and parses it.
pub fn resolve_machine_door_target(
    parsed: &MachineLine,
    address_beside: Option<&str>,
) -> Result<MachineDoorTarget, MachineJoinError> {
    let chosen_addr = address_beside
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| parsed.address())
        .ok_or_else(|| {
            MachineJoinError::refused(
                MACHINE_ADDRESS_MISSING,
                "no outside door address in the machine line; pass one with --address",
            )
        })?;
    parse_machine_door_address(chosen_addr)
}

/// Opens a joining-machine WebSocket connection to the showing machine's outside door, proving
/// `key` and `parsed.offer()` at upgrade time before any local folder is touched.
pub fn connect_machine_join(
    target: &MachineDoorTarget,
    key: &OwnKey,
    parsed: &MachineLine,
    device: DeviceClass,
) -> Result<(Wire<MachineStream>, PairingAnswer), MachineJoinError> {
    match target {
        MachineDoorTarget::Tcp {
            connect,
            uri,
            sealed: true,
        } => {
            let (mut tls, binding) = SealedStream::connect_tcp(connect, Some(JOIN_IO_TIMEOUT))
                .map_err(|e| {
                    MachineJoinError::transport(format!("could not connect to outside door: {e}"))
                })?;
            let challenge = read_sealed_machine_join_greeting(&mut tls, &binding, parsed)?;
            Wire::open_as_machine_join_with_challenge(
                MachineStream::Sealed(Box::new(tls)),
                uri,
                key,
                parsed,
                device,
                &challenge,
                Some(binding.as_bytes()),
                None,
            )
        }
        MachineDoorTarget::Tcp {
            connect,
            uri,
            sealed: false,
        } => {
            let stream = TcpStream::connect(connect).map_err(|e| {
                MachineJoinError::transport(format!("could not connect to outside door: {e}"))
            })?;
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(JOIN_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(JOIN_IO_TIMEOUT));
            Wire::open_as_machine_join(MachineStream::Tcp(stream), uri, key, parsed, device, None)
        }
        MachineDoorTarget::Unix { path, uri } => {
            let stream = UnixStream::connect(path).map_err(|e| {
                MachineJoinError::transport(format!("could not connect to outside door: {e}"))
            })?;
            let _ = stream.set_read_timeout(Some(JOIN_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(JOIN_IO_TIMEOUT));
            Wire::open_as_machine_join(MachineStream::Unix(stream), uri, key, parsed, device, None)
        }
    }
}

/// Submits the single `machine.redeem` RPC on an admitted joining-machine WebSocket and closes it.
pub fn submit_machine_redeem<S: Read + Write>(
    mut wire: Wire<S>,
    key: &OwnKey,
    answer: &PairingAnswer,
    peer_door: Option<&str>,
) -> Result<MachineJoinRedeemResult, MachineJoinError> {
    let answer_raw =
        core_base::hex::encode(&postcard::to_allocvec(answer).expect("pairing answer encodes"));
    let req = json!({
        "verb": "machine.redeem",
        "answer_raw": answer_raw,
        "peer_door": peer_door,
    })
    .to_string();
    let reply_bytes = wire
        .call_reply(key, 1, req.as_bytes())
        .map_err(|e| MachineJoinError::transport(format!("machine redeem failed: {e}")))?;
    let _ = wire.close();
    decode_machine_redeem(&reply_bytes)
}

/// Decode the same single-operation reply on a door or authenticated JOIN stream.
pub fn decode_machine_redeem(
    reply_bytes: &[u8],
) -> Result<MachineJoinRedeemResult, MachineJoinError> {
    let result = parse_rpc_result(reply_bytes)?;
    match result.get("answer").and_then(Value::as_str) {
        Some("done") => {
            let machine: MachineId =
                serde_json::from_value(result.get("machine").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("redeem reply missing machine id"))?;
            let vault: VaultId =
                serde_json::from_value(result.get("vault").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("redeem reply missing vault id"))?;
            let admitted_on: MachineId =
                serde_json::from_value(result.get("admitted_on").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("redeem reply missing admitted_on"))?;
            let peer_door = result
                .get("peer_door")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let already_paired = result
                .get("already_paired")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Ok(MachineJoinRedeemResult::Done {
                machine,
                vault,
                admitted_on,
                peer_door,
                already_paired,
            })
        }
        Some("waiting") => {
            let word = result
                .get("word")
                .and_then(Value::as_str)
                .unwrap_or(MACHINE_JOIN_WAITING)
                .to_owned();
            let why = result
                .get("why")
                .and_then(Value::as_str)
                .unwrap_or("pairing answer waits on the showing machine for one press of the Owner")
                .to_owned();
            let link: PairingLinkId =
                serde_json::from_value(result.get("link").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("waiting reply missing link id"))?;
            let machine: MachineId =
                serde_json::from_value(result.get("machine").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("waiting reply missing machine id"))?;
            let vault: VaultId =
                serde_json::from_value(result.get("vault").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("waiting reply missing vault id"))?;
            let admitted_on: MachineId =
                serde_json::from_value(result.get("admitted_on").cloned().unwrap_or(Value::Null))
                    .map_err(|_| MachineJoinError::transport("waiting reply missing admitted_on"))?;
            Ok(MachineJoinRedeemResult::Waiting {
                word,
                why,
                link,
                machine,
                vault,
                admitted_on,
            })
        }
        _ => Err(MachineJoinError::transport(
            "outside door gave an unexpected answer for machine redeem",
        )),
    }
}

pub fn parse_rpc_result(bytes: &[u8]) -> Result<Value, MachineJoinError> {
    let reply: Value = serde_json::from_slice(bytes)
        .map_err(|_| MachineJoinError::transport("outside door reply is not JSON"))?;
    if let Some(err) = reply.get("error") {
        let word = err
            .pointer("/data/word")
            .and_then(Value::as_str)
            .unwrap_or("host.door")
            .to_owned();
        let why = err
            .pointer("/data/why")
            .and_then(Value::as_str)
            .or_else(|| err.get("message").and_then(Value::as_str))
            .unwrap_or("refused by outside door")
            .to_owned();
        return Err(MachineJoinError::refused(word, why));
    }
    reply.get("result").cloned().ok_or_else(|| {
        MachineJoinError::transport("outside door reply has neither result nor error")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_secret::Keystore;
    use core_vault::checkpoint::{PairingPin, QuorumPolicy};

    fn sample_offer() -> ChallengeBoundPin {
        let mut ks = Keystore::in_memory();
        let root_h = ks.generate();
        let root_key = ks.public(&root_h).unwrap();
        let vault = VaultId(Id::of(Purpose::new("test.vault"), &[b"v1"]));
        let pin = PairingPin {
            vault,
            checkpoint: Some(core_vault::checkpoint::CheckpointId::of(&[b"cp1"])),
            quorum: QuorumPolicy::owner_roots([root_key]),
        };
        ChallengeBoundPin {
            link: PairingLinkId(Id::of(Purpose::new("test.link"), &[b"link-1"])),
            challenge: [0x5au8; 32],
            pin,
            shown_on: MachineId(Id::of(Purpose::new("test.machine"), &[b"m1"])),
        }
    }

    #[test]
    fn machine_line_round_trips_chat_safe_with_and_without_address_and_hides_challenge() {
        let offer = sample_offer();
        for addr in [
            Some("127.0.0.1:45123"),
            None,
            Some("vault.example.org:9000"),
        ] {
            let line = MachineLine::new(addr.map(str::to_owned), offer.clone());
            let encoded = line.encode();
            assert!(encoded.starts_with(MACHINE_LINE_PREFIX));
            assert!(
                encoded
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "line must stay chat-safe [a-z0-9-]: {encoded}"
            );
            let parsed = MachineLine::parse(&format!("  {encoded}\n")).expect("parses");
            assert_eq!(parsed, line);
            let debug = format!("{parsed:?}");
            assert!(debug.contains("[hidden]"));
            assert!(!debug.contains(&core_base::hex::encode(&offer.challenge)));
        }
    }

    #[test]
    fn unreadable_machine_lines_are_refused_by_word_without_echoing_input() {
        let valid = MachineLine::new(Some("127.0.0.1:9000".into()), sample_offer()).encode();
        let mut flipped = valid.as_bytes().to_vec();
        let last = flipped.len() - 1;
        flipped[last] = if flipped[last] == b'0' { b'1' } else { b'0' };
        let flipped = String::from_utf8(flipped).unwrap();

        let empty_err = MachineLine::parse("").expect_err("must refuse empty machine line");
        assert_eq!(empty_err.word(), MACHINE_LINE_UNREADABLE);
        assert!(!empty_err.is_transport());

        let non_empty_bad_cases = [
            "not-a-machine-line".to_owned(),
            MACHINE_LINE_PREFIX.to_owned(),
            format!("{MACHINE_LINE_PREFIX}zzzz"),
            valid[..valid.len() - 2].to_owned(),
            flipped,
            format!("{valid}00"),
            format!("{} {}", &valid[..24], &valid[24..]),
            valid.to_ascii_uppercase(),
        ];
        for bad in non_empty_bad_cases {
            let err = MachineLine::parse(&bad).expect_err("must refuse unreadable line");
            assert_eq!(err.word(), MACHINE_LINE_UNREADABLE);
            assert!(!err.is_transport());
            assert!(!err.to_string().contains(&bad));
        }
    }

    #[test]
    fn machine_door_address_parser_handles_sealed_plain_unix_and_refuses_unknown_or_empty() {
        assert_eq!(
            parse_machine_door_address("127.0.0.1:9000").unwrap(),
            MachineDoorTarget::Tcp {
                connect: "127.0.0.1:9000".into(),
                uri: "wss://127.0.0.1:9000/door".into(),
                sealed: true,
            }
        );
        assert_eq!(
            parse_machine_door_address("wss://example.com:443/door").unwrap(),
            MachineDoorTarget::Tcp {
                connect: "example.com:443".into(),
                uri: "wss://example.com:443/door".into(),
                sealed: true,
            }
        );
        assert_eq!(
            parse_machine_door_address("ws://127.0.0.1:9000/custom").unwrap(),
            MachineDoorTarget::Tcp {
                connect: "127.0.0.1:9000".into(),
                uri: "ws://127.0.0.1:9000/custom".into(),
                sealed: false,
            }
        );
        assert_eq!(
            parse_machine_door_address("unix:/tmp/door.sock").unwrap(),
            MachineDoorTarget::Unix {
                path: PathBuf::from("/tmp/door.sock"),
                uri: "ws://localhost/door".into(),
            }
        );
        assert_eq!(
            parse_machine_door_address("https://example.com:443/door")
                .unwrap_err()
                .word(),
            MACHINE_LINE_UNREADABLE
        );
        assert_eq!(
            parse_machine_door_address("   ").unwrap_err().word(),
            MACHINE_ADDRESS_MISSING
        );
    }

    #[test]
    fn machine_line_debug_hides_address_and_decode_machine_redeem_handles_outcomes() {
        let offer = sample_offer();
        let line = MachineLine::new(Some("oneiron-peer1:secretroute".into()), offer.clone());
        let debug = format!("{line:?}");
        assert!(debug.contains("has_address: true"));
        assert!(!debug.contains("oneiron-peer1:secretroute"));

        let machine = MachineId(Id::of(Purpose::new("test.machine"), &[b"m2"]));
        let done_json = json!({
            "result": {
                "answer": "done",
                "machine": machine,
                "vault": offer.pin.vault,
                "admitted_on": offer.shown_on,
                "already_paired": false,
            }
        })
        .to_string();
        assert_eq!(
            decode_machine_redeem(done_json.as_bytes()).unwrap(),
            MachineJoinRedeemResult::Done {
                machine,
                vault: offer.pin.vault,
                admitted_on: offer.shown_on,
                peer_door: None,
                already_paired: false,
            }
        );

        let waiting_json = json!({
            "result": {
                "answer": "waiting",
                "word": MACHINE_JOIN_WAITING,
                "why": "needs owner press",
                "link": offer.link,
                "machine": machine,
                "vault": offer.pin.vault,
                "admitted_on": offer.shown_on,
            }
        })
        .to_string();
        assert_eq!(
            decode_machine_redeem(waiting_json.as_bytes()).unwrap(),
            MachineJoinRedeemResult::Waiting {
                word: MACHINE_JOIN_WAITING.into(),
                why: "needs owner press".into(),
                link: offer.link,
                machine,
                vault: offer.pin.vault,
                admitted_on: offer.shown_on,
            }
        );

        let refused_json = json!({
            "error": { "data": { "word": "machine.link_used", "why": "iroh machine join refused" } }
        })
        .to_string();
        let err = decode_machine_redeem(refused_json.as_bytes()).unwrap_err();
        assert_eq!(err.word(), "machine.link_used");
        assert!(!err.is_transport());
    }
}
