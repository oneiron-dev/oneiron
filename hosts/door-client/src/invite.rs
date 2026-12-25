//! One-line link invitations and joining a vault over the outside WebSocket door.
//!
//! An invitation line has the form `oneiron-invite-1-<hex>`, where `<hex>` is lowercase hex of
//! `postcard(payload) || tag4`:
//! - `payload`: version `1`, optional reachable outside-door address, optional vault id, this
//!   machine's id, the invitation's id, and the 32-byte link secret;
//! - `tag4`: first four digest bytes of a keyed BLAKE3 integrity tag over the encoded payload.
//!
//! Its alphabet is strictly `[a-z0-9-]`: a single token with no whitespace, no URL scheme and no
//! Markdown punctuation, so it survives chat messages whole. Only the host program and this client
//! parse its parts. Secret bytes are held in [`zeroize::Zeroizing`] and never appear in `Debug`
//! output or error strings.

use crate::OwnKey;
use crate::ws::{SealedStream, Wire};
use core_base::fingerprint::{Id, Purpose};
use core_people::{InvitationId, PersonId};
use core_secret::{PublicKey, Signature};
use core_vault::{ActBody, VaultId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::error::Error;
use std::fmt;
use std::io;
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::{Zeroize, Zeroizing};

/// Prefix of every version-1 one-line invitation token.
pub const INVITE_LINE_PREFIX: &str = "oneiron-invite-1-";

/// Refusal word when no reachable outside-door address is known (in the invite answer and on join).
pub const INVITE_ADDRESS_MISSING: &str = "host.invite_address_missing";

/// Refusal word when an invitation line cannot be read, parsed, or fails its integrity check.
pub const INVITE_LINE_UNREADABLE: &str = "host.invite_line_unreadable";

/// Refusal word when the outside door answered a challenge for another vault or machine.
pub const INVITE_WRONG_DOOR: &str = "host.invite_wrong_door";

/// Refusal word when a `wss://` address is requested before the outside door serves TLS.
pub const INVITE_TLS_UNSUPPORTED: &str = "host.invite_tls_unsupported";

/// HTTP upgrade header carrying a hex-encoded JSON [`InviteeProof`].
pub const INVITE_PROOF_HEADER: &str = "X-Oneiron-Invite-Proof";

/// HTTP 401 header carrying the canonical refusal word (`Name`) on a refused invitee upgrade.
pub const REFUSAL_HEADER: &str = "X-Oneiron-Refusal";

const INVITE_LINE_VERSION: u8 = 1;
const TAG_LEN: usize = 4;
const JOIN_IO_TIMEOUT: Duration = Duration::from_secs(30);
const PURPOSE_INVITE_LINE_CHECK: Purpose = Purpose::new("host.invite_line.check");

#[derive(Serialize, Deserialize)]
struct LinePayload {
    version: u8,
    address: Option<String>,
    vault: Option<VaultId>,
    machine: Id,
    invitation: InvitationId,
    secret: [u8; 32],
}

/// A parsed one-line invitation carrying the outside door's optional address, the vault's id,
/// the admitting machine's id, the invitation's id, and the link secret.
#[derive(Clone, PartialEq, Eq)]
pub struct InviteLine {
    address: Option<String>,
    vault: Option<VaultId>,
    machine: Id,
    invitation: InvitationId,
    secret: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for InviteLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InviteLine")
            .field("address", &self.address)
            .field("vault", &self.vault)
            .field("machine", &self.machine)
            .field("invitation", &self.invitation)
            .field("secret", &"[hidden]")
            .finish()
    }
}

impl InviteLine {
    /// Constructs an invitation line from its parts. An empty or whitespace-only `address` is
    /// stored as `None`.
    pub fn new(
        address: Option<String>,
        vault: Option<VaultId>,
        machine: Id,
        invitation: InvitationId,
        secret: [u8; 32],
    ) -> Self {
        let address = address
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty());
        Self {
            address,
            vault,
            machine,
            invitation,
            secret: Zeroizing::new(secret),
        }
    }

    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    pub fn vault(&self) -> Option<VaultId> {
        self.vault
    }

    pub fn machine(&self) -> Id {
        self.machine
    }

    pub fn invitation(&self) -> InvitationId {
        self.invitation
    }

    pub fn secret(&self) -> &[u8; 32] {
        &self.secret
    }

    /// Encodes this invitation as one chat-safe ASCII line (`oneiron-invite-1-<hex>`).
    pub fn encode(&self) -> String {
        let payload = LinePayload {
            version: INVITE_LINE_VERSION,
            address: self.address.clone(),
            vault: self.vault,
            machine: self.machine,
            invitation: self.invitation,
            secret: *self.secret,
        };
        let mut bytes =
            Zeroizing::new(postcard::to_allocvec(&payload).expect("invite line encodes"));
        let tag = integrity_tag(&bytes);
        bytes.extend_from_slice(&tag);
        let mut out = String::with_capacity(INVITE_LINE_PREFIX.len() + bytes.len() * 2);
        out.push_str(INVITE_LINE_PREFIX);
        core_base::hex::encode_into(&bytes, &mut out);
        out
    }

    /// Parses one invitation line. Refuses any malformed, truncated, corrupted, or unknown-version
    /// text with [`INVITE_LINE_UNREADABLE`], never reflecting the input text in the error.
    pub fn parse(text: &str) -> Result<Self, InviteError> {
        let unreadable =
            || InviteError::refused(INVITE_LINE_UNREADABLE, "the invite line does not read");
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(unreadable());
        }
        let hex_part = trimmed
            .strip_prefix(INVITE_LINE_PREFIX)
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
        if !rest.is_empty() || payload.version != INVITE_LINE_VERSION {
            payload.secret.zeroize();
            return Err(unreadable());
        }
        if let Some(addr) = &payload.address
            && (addr.trim().is_empty()
                || addr != addr.trim()
                || addr.chars().any(|c| c.is_whitespace() || c.is_control()))
        {
            payload.secret.zeroize();
            return Err(unreadable());
        }
        let secret = Zeroizing::new(payload.secret);
        payload.secret.zeroize();
        Ok(Self {
            address: payload.address,
            vault: payload.vault,
            machine: payload.machine,
            invitation: payload.invitation,
            secret,
        })
    }
}

fn integrity_tag(body: &[u8]) -> [u8; TAG_LEN] {
    let stored = Id::of_secret(PURPOSE_INVITE_LINE_CHECK, &[body]).to_stored();
    let mut tag = [0u8; TAG_LEN];
    tag.copy_from_slice(&stored[1..1 + TAG_LEN]);
    tag
}

/// Pre-upgrade proof sent by an invitee whose key speaks for nobody on `X-Oneiron-Invite-Proof`.
#[derive(Clone, Serialize, Deserialize)]
pub struct InviteeProof {
    pub invitation: InvitationId,
    pub secret: [u8; 32],
    pub key: PublicKey,
    pub signature: Signature,
}

impl fmt::Debug for InviteeProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InviteeProof")
            .field("invitation", &self.invitation)
            .field("secret", &"[hidden]")
            .field("key", &self.key)
            .finish()
    }
}

impl Drop for InviteeProof {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

/// Structured error returned by [`InviteLine::parse`], [`Wire::open_as_invitee`], and
/// [`join_by_invite_line`]. Never carries secret bytes or raw invite lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteError {
    word: String,
    why: String,
}

impl InviteError {
    pub fn refused(word: impl Into<String>, why: impl Into<String>) -> Self {
        Self {
            word: word.into(),
            why: why.into(),
        }
    }

    pub fn transport(why: impl Into<String>) -> Self {
        Self::refused("host.door", why)
    }

    pub fn key(why: impl Into<String>) -> Self {
        let why = why.into();
        let word = why
            .split_once(':')
            .map(|(head, _)| head.trim())
            .filter(|head| head.starts_with("host."))
            .unwrap_or("host.key_folder")
            .to_owned();
        Self { word, why }
    }

    pub fn word(&self) -> &str {
        &self.word
    }

    pub fn why(&self) -> &str {
        &self.why
    }
}

impl fmt::Display for InviteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.word, self.why)
    }
}

impl Error for InviteError {}

/// Outcome of joining a vault by an invitation line over the outside door.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedByLine {
    pub person: PersonId,
    pub key: PublicKey,
    pub invitation: InvitationId,
    pub vault: Option<VaultId>,
    pub machine: Id,
    pub created_key: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum DoorTarget {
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

fn parse_door_address(raw: &str) -> Result<DoorTarget, InviteError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(InviteError::refused(
            INVITE_ADDRESS_MISSING,
            "no outside door address in the invite line or beside it",
        ));
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(InviteError::refused(
            INVITE_LINE_UNREADABLE,
            "the outside door address contains whitespace or control characters",
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("wss://") {
        let (authority, path) = match rest.find('/') {
            Some(pos) => (&rest[..pos], &rest[pos..]),
            None => (rest, ""),
        };
        if authority.is_empty() {
            return Err(InviteError::refused(
                INVITE_LINE_UNREADABLE,
                "the outside door address names no host",
            ));
        }
        let uri = if path.is_empty() {
            format!("wss://{authority}/door")
        } else {
            trimmed.to_owned()
        };
        return Ok(DoorTarget::Tcp {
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
            return Err(InviteError::refused(
                INVITE_LINE_UNREADABLE,
                "the outside door address names no host",
            ));
        }
        let uri = if path.is_empty() {
            format!("ws://{authority}/door")
        } else {
            trimmed.to_owned()
        };
        return Ok(DoorTarget::Tcp {
            connect: authority.to_owned(),
            uri,
            sealed: false,
        });
    }
    if let Some(path) = trimmed.strip_prefix("unix:") {
        if path.is_empty() {
            return Err(InviteError::refused(
                INVITE_LINE_UNREADABLE,
                "empty Unix socket address for outside door",
            ));
        }
        return Ok(DoorTarget::Unix {
            path: PathBuf::from(path),
            uri: "ws://localhost/door".to_owned(),
        });
    }
    if trimmed.contains("://") {
        return Err(InviteError::refused(
            INVITE_LINE_UNREADABLE,
            "unsupported scheme in outside door address",
        ));
    }
    Ok(DoorTarget::Tcp {
        connect: trimmed.to_owned(),
        uri: format!("wss://{trimmed}/door"),
        sealed: true,
    })
}

/// Joins a vault over its outside WebSocket door using a one-line invitation and a keys folder.
///
/// Parses `line` and validates the resolved address before touching `keys_folder` or connecting.
/// Creates a signing key in `keys_folder` if none stands there (or opens the existing one without
/// overwriting it), connects to the outside door as the invitee, prepares and signs the accept as
/// that key's first act in a rooted vault, and lands it.
pub fn join_by_invite_line(
    line: &str,
    keys_folder: &Path,
    address_beside: Option<&str>,
) -> Result<JoinedByLine, InviteError> {
    let parsed = InviteLine::parse(line)?;
    let chosen_addr = address_beside
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| parsed.address())
        .ok_or_else(|| {
            InviteError::refused(
                INVITE_ADDRESS_MISSING,
                "no outside door address in the invite line; pass one beside the line",
            )
        })?;
    let target = parse_door_address(chosen_addr)?;
    let (key, created_key) = OwnKey::open_or_make(keys_folder).map_err(InviteError::key)?;

    match target {
        DoorTarget::Tcp {
            connect,
            uri,
            sealed: true,
        } => {
            let (tls, binding) = SealedStream::connect_tcp(&connect, Some(JOIN_IO_TIMEOUT))
                .map_err(|e| {
                    InviteError::transport(format!("could not connect to outside door: {e}"))
                })?;
            let wire =
                Wire::open_as_invitee_sealed_stream(tls, binding, &uri, &key, &parsed, None)?;
            finish_join(wire, &key, &parsed, created_key)
        }
        DoorTarget::Tcp {
            connect,
            uri,
            sealed: false,
        } => {
            let stream = TcpStream::connect(&connect).map_err(|e| {
                InviteError::transport(format!("could not connect to outside door: {e}"))
            })?;
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(JOIN_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(JOIN_IO_TIMEOUT));
            let wire = Wire::open_as_invitee(stream, &uri, &key, &parsed, None)?;
            finish_join(wire, &key, &parsed, created_key)
        }
        DoorTarget::Unix { path, uri } => {
            let stream = UnixStream::connect(&path).map_err(|e| {
                InviteError::transport(format!("could not connect to outside door: {e}"))
            })?;
            let _ = stream.set_read_timeout(Some(JOIN_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(JOIN_IO_TIMEOUT));
            let wire = Wire::open_as_invitee(stream, &uri, &key, &parsed, None)?;
            finish_join(wire, &key, &parsed, created_key)
        }
    }
}

fn finish_join<S: io::Read + io::Write>(
    mut wire: Wire<S>,
    key: &OwnKey,
    line: &InviteLine,
    created_key: bool,
) -> Result<JoinedByLine, InviteError> {
    // Step 1: prepare (in a rooted vault returns the ActBody to sign as act #1).
    let prepare_req = json!({
        "verb": core_people::invitee::ACCEPT_INVITE.as_str(),
        "step": "prepare",
        "invitation": line.invitation(),
    })
    .to_string();
    let prep_bytes = wire
        .call_reply(key, 1, prepare_req.as_bytes())
        .map_err(|e| InviteError::transport(format!("prepare failed: {e}")))?;
    let prep_result = parse_rpc_result(&prep_bytes)?;
    let rooted = prep_result
        .get("rooted")
        .and_then(Value::as_bool)
        .ok_or_else(|| InviteError::transport("prepare reply missing rooted flag"))?;
    let signed_act_raw = if rooted {
        let hex_body = prep_result
            .get("act_body_raw")
            .and_then(Value::as_str)
            .ok_or_else(|| InviteError::transport("prepare reply missing act_body_raw"))?;
        let raw_body = core_base::hex::decode_vec_any_case(hex_body)
            .ok_or_else(|| InviteError::transport("prepare reply act_body_raw is not hex"))?;
        let body: ActBody = postcard::from_bytes(&raw_body)
            .map_err(|_| InviteError::transport("prepare reply act_body does not decode"))?;
        let signed = key
            .sign_invitee_act(body, line)
            .map_err(|why| InviteError::refused("host.invite_bad_act", why))?;
        let raw_signed = postcard::to_allocvec(&signed).expect("signed invitee accept encodes");
        Some(core_base::hex::encode(&raw_signed))
    } else {
        None
    };

    // Step 2: land the accept on the invitation.
    let land_req = json!({
        "verb": core_people::invitee::ACCEPT_INVITE.as_str(),
        "step": "land",
        "invitation": line.invitation(),
        "signed_act_raw": signed_act_raw,
    })
    .to_string();
    let land_bytes = wire
        .call_reply(key, 2, land_req.as_bytes())
        .map_err(|e| InviteError::transport(format!("land failed: {e}")))?;
    let _ = wire.close();
    let land_result = parse_rpc_result(&land_bytes)?;
    if land_result.get("answer").and_then(Value::as_str) != Some("done") {
        return Err(InviteError::transport(
            "outside door did not answer done for invitee accept",
        ));
    }
    let person: PersonId =
        serde_json::from_value(land_result.get("output").cloned().unwrap_or(Value::Null))
            .map_err(|_| InviteError::transport("invitee accept output is not a PersonId"))?;

    Ok(JoinedByLine {
        person,
        key: key.public(),
        invitation: line.invitation(),
        vault: line.vault(),
        machine: line.machine(),
        created_key,
    })
}

fn parse_rpc_result(bytes: &[u8]) -> Result<Value, InviteError> {
    let reply: Value = serde_json::from_slice(bytes)
        .map_err(|_| InviteError::transport("outside door reply is not JSON"))?;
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
        return Err(InviteError::refused(word, why));
    }
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| InviteError::transport("outside door reply has neither result nor error"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_people::acts::{KIND_INVITEE_ACCEPTED, KeyClass};
    use core_people::invitee::{
        InvitationTerms, InviteeAccepted, InviterAdmission, secret_commitment,
    };
    use core_people::{PersonId, PersonKind};
    use core_secret::Keystore;

    fn sample_line(address: Option<&str>, vault: Option<VaultId>) -> InviteLine {
        let machine = Id::of(Purpose::new("test.machine"), &[b"m1"]);
        let invitation = InvitationId::of(&[b"inv-1"]);
        let secret = [0x5au8; 32];
        InviteLine::new(
            address.map(str::to_owned),
            vault,
            machine,
            invitation,
            secret,
        )
    }

    #[test]
    fn invite_line_round_trips_chat_safe_with_and_without_address_and_hides_secret_in_debug() {
        let vault = Some(VaultId(Id::of(Purpose::new("test.vault"), &[b"v1"])));
        for line in [
            sample_line(Some("127.0.0.1:45123"), vault),
            sample_line(None, vault),
            sample_line(Some("vault.example.org:9000"), None),
        ] {
            let encoded = line.encode();
            assert!(encoded.starts_with(INVITE_LINE_PREFIX));
            assert!(
                encoded
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "line must stay chat-safe [a-z0-9-]: {encoded}"
            );
            let parsed = InviteLine::parse(&format!("  {encoded}\n")).expect("parses");
            assert_eq!(parsed, line);
            let debug = format!("{parsed:?}");
            assert!(debug.contains("[hidden]"));
            assert!(!debug.contains(&core_base::hex::encode(line.secret())));
        }
    }

    #[test]
    fn unreadable_invite_lines_are_refused_by_word_without_echoing_input() {
        let valid = sample_line(Some("127.0.0.1:9000"), None).encode();
        let mut flipped = valid.as_bytes().to_vec();
        let last = flipped.len() - 1;
        flipped[last] = if flipped[last] == b'0' { b'1' } else { b'0' };
        let flipped = String::from_utf8(flipped).unwrap();

        let bad_cases = [
            "".to_owned(),
            "not-an-invite-line".to_owned(),
            INVITE_LINE_PREFIX.to_owned(),
            format!("{INVITE_LINE_PREFIX}zzzz"),
            valid[..valid.len() - 2].to_owned(),
            flipped,
            format!("{valid}00"),
            format!("{} {}", &valid[..24], &valid[24..]),
            valid.to_ascii_uppercase(),
        ];
        for bad in bad_cases {
            let err = InviteLine::parse(&bad).expect_err("must refuse unreadable line");
            assert_eq!(err.word(), INVITE_LINE_UNREADABLE);
            if bad.len() > 8 {
                assert!(!err.to_string().contains(&bad));
            }
        }
    }

    #[test]
    fn door_address_parser_handles_sealed_plain_unix_and_refuses_unknown_or_empty() {
        assert_eq!(
            parse_door_address("127.0.0.1:9000").unwrap(),
            DoorTarget::Tcp {
                connect: "127.0.0.1:9000".into(),
                uri: "wss://127.0.0.1:9000/door".into(),
                sealed: true,
            }
        );
        assert_eq!(
            parse_door_address("wss://example.com:443/door").unwrap(),
            DoorTarget::Tcp {
                connect: "example.com:443".into(),
                uri: "wss://example.com:443/door".into(),
                sealed: true,
            }
        );
        assert_eq!(
            parse_door_address("ws://127.0.0.1:9000/custom").unwrap(),
            DoorTarget::Tcp {
                connect: "127.0.0.1:9000".into(),
                uri: "ws://127.0.0.1:9000/custom".into(),
                sealed: false,
            }
        );
        assert_eq!(
            parse_door_address("https://example.com:443/door")
                .unwrap_err()
                .word(),
            INVITE_LINE_UNREADABLE
        );
        assert_eq!(
            parse_door_address("   ").unwrap_err().word(),
            INVITE_ADDRESS_MISSING
        );
    }

    #[test]
    fn sign_invitee_act_refuses_wrong_kind_seq_or_invitation() {
        let dir = tempfile::tempdir().unwrap();
        let (key, created) = OwnKey::open_or_make(dir.path()).unwrap();
        assert!(created);
        let (_, created_again) = OwnKey::open_or_make(dir.path()).unwrap();
        assert!(!created_again);

        let vault = Some(VaultId(Id::of(Purpose::new("test.vault"), &[b"v"])));
        let line = sample_line(Some("127.0.0.1:9000"), vault);
        let mut inviter_ks = Keystore::in_memory();
        let inviter_h = inviter_ks.generate();
        let inviter_pub = inviter_ks.public(&inviter_h).unwrap();
        let terms = InvitationTerms {
            vault,
            invitation: line.invitation(),
            person: PersonId::of(&[b"bob"]),
            kind: PersonKind::Human,
            inviter: PersonId::of(&[b"ann"]),
            machine: line.machine(),
            ends_at: Default::default(),
            secret: secret_commitment(&line.invitation(), line.secret()),
            invitee_key: None,
        };
        let sig = inviter_ks
            .sign(
                &inviter_h,
                core_people::invitee::PURPOSE_INVITER_ADMISSION,
                &terms.message(),
            )
            .unwrap();
        let accepted = InviteeAccepted {
            admission: InviterAdmission {
                terms,
                key: inviter_pub,
                signature: sig,
            },
            secret: *line.secret(),
            key: key.public(),
            class: KeyClass::Device,
        };
        let good = ActBody {
            vault,
            kind: KIND_INVITEE_ACCEPTED,
            payload: postcard::to_allocvec(&accepted).unwrap(),
            signer: key.public(),
            seq: 1,
            parents: Vec::new(),
            at: Default::default(),
            actor: None,
        };
        assert!(key.sign_invitee_act(good.clone(), &line).is_ok());

        let mut wrong_seq = good.clone();
        wrong_seq.seq = 2;
        assert!(key.sign_invitee_act(wrong_seq, &line).is_err());

        let mut wrong_kind = good.clone();
        wrong_kind.kind = core_base::register::Name::new("grant.act.give");
        assert!(key.sign_invitee_act(wrong_kind, &line).is_err());

        let mut wrong_secret = accepted.clone();
        wrong_secret.secret[0] ^= 0xff;
        let mut wrong_payload = good;
        wrong_payload.payload = postcard::to_allocvec(&wrong_secret).unwrap();
        assert!(key.sign_invitee_act(wrong_payload, &line).is_err());
    }
}
