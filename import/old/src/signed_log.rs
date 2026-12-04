// PORTED FROM crates/oneiron-authority/src/authority/log_entry_op.rs @ fc850abbb26
//! The old signed log (AUTHORITY_LOG schema 1): the frame of one entry, its signatures and its 49 kinds by name.
//!
//! Ported for the decode alone, with what it reads of the files beside it: the keys, the transcript domain and the
//! bounds of `constants.rs`, the frame's layout of `wire_encode.rs` (`entry_value`, `key_value`, `signature_value`)
//! and `wire_decode.rs` (`decode_entry_value`, `decode_signature`), the frame's rules of `validate_shape`, the
//! signature check of `crypto.rs` (Ed25519 `verify_strict`, weak keys refused) and the hash of
//! `authority_entry_hash` / `genesis_vault_id`.
//!
//! What it checks today: one MessagePack map, no byte after it, the eight keys in their pinned order and nothing
//! else, the bytes exactly as the old encoder writes them (shortest forms), schema 1; the parents sorted, each once,
//! at most 32 (a frontier join names any number); at most 8 co-signers, ordered by key, none the signer; a genesis
//! with no parent, no vault id and no co-signer, every other entry with its vault id; every signature over the
//! pinned transcript. Then the kind's payload, as `decode_op` and `validate_op` read it: twelve kinds are checked
//! ([`CHECKED_LOG_KINDS`]); every other kind's payload is not checked yet, so a well-formed, well-signed entry of one
//! of the other 37 kinds is REFUSED by its kind's name
//! ([`ImportRefusal::NotCheckedYet`]), never passed. A key is Ed25519 (strong) or P-256 (its canonical compressed
//! form), and a signature is checked as `crypto.rs` checks it: Ed25519 `verify_strict`, or P-256 ECDSA over SHA-256
//! with 64 raw bytes r || s whose s lies in the low half. A passkey's assertion in its envelope (a P-256 signature of
//! another length, `webauthn_assertion.rs`) is refused by name: not checked yet.

use std::io::Cursor;

use ed25519_dalek::{Signature, VerifyingKey};
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature as P256Signature, VerifyingKey as P256Key};
use rmpv::Value;

use crate::refusal::over;
use crate::{CEILINGS, ImportRefusal, OldEntityId};

/// The 49 kinds of the old signed log, by their name on disk (`AuthorityOp`; LIFT-MAP section 6).
pub const OLD_LOG_KINDS: [&str; 49] = [
    "slip_mint", "slip_revoke", "slip_consume", "slip_grant_revoke", "removal_archive_consume", "agent_grant_act",
    "grant_travel", "genesis", "enroll_device", "revoke_device", "rotate_key", "re_root", "owner_root",
    "owner_key_enroll", "owner_handover", "device_succession", "root_appointment", "restored_machine_join",
    "recovery_hold", "recovery_hold_answer", "bind_actor", "rebind_actor", "revoke_actor", "membership_execution",
    "critical_write_confirm", "federation_confirm", "federation_lifecycle", "world_privacy", "world_key_wraps",
    "residence_directive", "residence_result", "owner_work_request", "owner_work_result", "owner_work_cancel",
    "export_supplement_imported", "custody_permit_piece", "export_act", "machine_profile", "checkpoint_policy",
    "home_node_pick", "home_candidacy", "full_copy_mark", "frontier_join", "origin_cut", "policy_setting",
    "setting_copy", "setting_pack_head", "conversation_training", "conversation_training_vault",
];

/// The kinds whose payload this reader checks; every other kind of [`OLD_LOG_KINDS`] is refused by its name.
pub const CHECKED_LOG_KINDS: [&str; 12] = [
    "genesis", "slip_revoke", "slip_consume", "slip_grant_revoke", "removal_archive_consume", "enroll_device",
    "revoke_device", "rotate_key", "re_root", "bind_actor", "rebind_actor", "revoke_actor",
];

/// The keys of an entry, in the old encoder's order (`AUTHORITY_ENTRY_KEYS`).
const ENTRY_KEYS: [&str; 8] = ["schema_version", "vault_id", "seq", "parent_hashes", "op", "signer", "cosigns", "ts"];
/// The keys of a signature (`SIGNATURE_KEYS`).
const SIGNATURE_KEYS: [&str; 3] = ["suite", "public_key", "signature"];
/// The domain of the signed transcript (`AUTHORITY_TRANSCRIPT_DOMAIN`).
const TRANSCRIPT_DOMAIN: &[u8] = b"oneiron/authority/v1";
/// `MAX_PARENTS`, `MAX_COSIGNS`.
const MAX_PARENTS: usize = 32;
const MAX_COSIGNS: usize = 8;

fn refuse(reason: &'static str) -> ImportRefusal {
    ImportRefusal::OldBodyRefused { body: "signed log entry", reason }
}

/// A key of the old signed log (`AuthorityKey`): a strong Ed25519 key, or a P-256 key in its canonical compressed
/// SEC1 form. Ordered as the old key was (every Ed25519 key before every P-256 key, then by bytes): the order of an
/// entry's co-signers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OldKey {
    Ed25519([u8; 32]),
    P256([u8; 33]),
}

impl OldKey {
    /// The key as the old encoder writes it (`key_value`): `{suite, public_key}`.
    fn value(&self) -> Value {
        let (suite, bytes): (&str, &[u8]) = match self {
            Self::Ed25519(bytes) => ("ed25519", bytes),
            Self::P256(bytes) => ("p256", bytes),
        };
        Value::Map(vec![(Value::from("suite"), Value::from(suite)), (Value::from("public_key"), Value::Binary(bytes.to_vec()))])
    }
}

/// The BLAKE3 of one old entry's signed bytes: its hash, by which parents name it (`authority_entry_hash`). For a
/// genesis entry it is the vault's id (`genesis_vault_id`).
pub fn old_log_entry_hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

/// One entry of the old signed log whose frame, signatures and payload were checked. Only a genesis comes out
/// today; an entry of another kind is refused by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldLogEntry {
    /// [`old_log_entry_hash`] of the entry's bytes; for a genesis, the vault's id.
    pub hash: [u8; 32],
    pub seq: u64,
    /// The signer's key.
    pub signer: OldKey,
    /// Advisory, as it was: never a time to act on.
    pub ts: u64,
    pub op: OldLogOp,
}

/// The checked payload of an old entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OldLogOp {
    /// `genesis`: the first device, the nonce, and the commitment to the recovery secret (saved or dismissed).
    Genesis { device: OldDevice, genesis_nonce: [u8; 32], recovery_commitment: [u8; 32], recovery_saved: bool },
    SlipRevoke { slip_id: [u8; 32] },
    SlipConsume { slip_id: [u8; 32] },
    /// A Grant withdrawn, with the membership execution's receipt it belongs to.
    SlipGrantRevoke { grant: OldEntityId, membership_receipt: Option<OldEntityId> },
    /// The removal-archive door's spend of a one-shot slip, for the removed `member`.
    RemovalArchiveConsume { slip_id: [u8; 32], member: OldEntityId },
    EnrollDevice { device: OldDevice },
    RevokeDevice { key: OldKey },
    RotateKey { old_key: OldKey, new_device: OldDevice },
    /// A new root device; it holds the owner or the admin role.
    ReRoot { new_device: OldDevice },
    /// A roster key bound to the store actor it speaks for; `class` is human, agent or system; `epoch` is not zero.
    BindActor { key: OldKey, actor: OldEntityId, class: &'static str, epoch: u64 },
    /// The live binding of `key` replaced, with the same rules as a binding.
    RebindActor { key: OldKey, actor: OldEntityId, class: &'static str, epoch: u64 },
    /// The binding of `key` withdrawn at `epoch` (not zero).
    RevokeActor { key: OldKey, epoch: u64 },
}

/// `DeviceAuthority`: a key, its transport binding, its attestation, tier and role bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldDevice {
    pub key: OldKey,
    pub transport_key_binding: [u8; 32],
    pub attestation_kind: String,
    pub attestation_evidence: Vec<u8>,
    /// One of software, hardware, cloud_custodial.
    pub tier: &'static str,
    /// Owner 0x01, admin 0x02, agent 0x04, cloud 0x08, recovery 0x10.
    pub roles: u16,
}

/// Reads one entry of the old signed log: the frame and its signatures as described above, then its kind's payload.
/// A genesis whose payload holds comes out; an entry of any other kind whose frame and signatures hold is answered
/// `Err(NotCheckedYet("the old signed log's kind <name>"))`; every other answer names what broke.
pub fn decode_old_log_entry(bytes: &[u8]) -> Result<OldLogEntry, ImportRefusal> {
    over("an old signed log entry's bytes", bytes.len() as u64, CEILINGS.body_bytes)?;
    let mut cursor = Cursor::new(bytes);
    let value = rmpv::decode::read_value(&mut cursor).map_err(|_| refuse("entry is not valid MessagePack"))?;
    if cursor.position() != bytes.len() as u64 {
        return Err(refuse("trailing bytes after the entry"));
    }
    let mut canonical = Vec::with_capacity(bytes.len());
    rmpv::encode::write_value(&mut canonical, &value).map_err(|_| refuse("entry is not valid MessagePack"))?;
    if canonical != bytes {
        return Err(refuse("entry is not written in the shortest forms of the old encoder"));
    }
    let Value::Map(entries) = &value else {
        return Err(refuse("entry must be a map"));
    };
    if entries.len() != ENTRY_KEYS.len()
        || entries.iter().zip(ENTRY_KEYS).any(|((key, _), want)| key.as_str() != Some(want))
    {
        return Err(refuse("entry keys are not the eight pinned keys in their order"));
    }
    let field = |at: usize| &entries[at].1;
    if field(0).as_u64() != Some(1) {
        return Err(refuse("schema_version is not 1"));
    }
    let vault_id = match field(1) {
        Value::Nil => None,
        value => Some(hash(value)?),
    };
    let seq = field(2).as_u64().ok_or_else(|| refuse("seq must be a non-negative integer"))?;
    let Value::Array(parents) = field(3) else {
        return Err(refuse("parent_hashes must be an array"));
    };
    let parents = parents.iter().map(hash).collect::<Result<Vec<_>, _>>()?;
    let Value::Map(op) = field(4) else {
        return Err(refuse("op must be a map"));
    };
    let kinds: Vec<&str> = op.iter().filter(|(key, _)| key.as_str() == Some("kind")).filter_map(|(_, v)| v.as_str()).collect();
    let kind = match kinds.as_slice() {
        [kind] => OLD_LOG_KINDS.iter().find(|known| *known == kind).ok_or_else(|| refuse("op kind is not one of the 49"))?,
        _ => return Err(refuse("op must name its kind once")),
    };
    let signer = signature(field(5))?;
    let Value::Array(cosigns) = field(6) else {
        return Err(refuse("cosigns must be an array"));
    };
    let cosigns = cosigns.iter().map(signature).collect::<Result<Vec<_>, _>>()?;
    let ts = field(7).as_u64().ok_or_else(|| refuse("ts must be a non-negative integer"))?;

    // `validate_shape`, the frame's part.
    if (*kind != "frontier_join" && parents.len() > MAX_PARENTS) || cosigns.len() > MAX_COSIGNS {
        return Err(refuse("too many parents or co-signers"));
    }
    if parents.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(refuse("parents are not sorted, each once"));
    }
    match (*kind == "genesis", vault_id) {
        (true, None) if parents.is_empty() && cosigns.is_empty() => {}
        (true, _) => return Err(refuse("a genesis names no vault, no parent and no co-signer")),
        (false, None) => return Err(refuse("an entry after the genesis names its vault")),
        (false, Some(_)) => {}
    }
    let mut previous: Option<&OldKey> = None;
    for cosign in &cosigns {
        if cosign.key == signer.key || previous.is_some_and(|previous| previous >= &cosign.key) {
            return Err(refuse("co-signers are not ordered by key, each once, none the signer"));
        }
        previous = Some(&cosign.key);
    }

    // The transcript (`transcript_value`): the entry without its signatures, the signer's key, the co-signers' keys.
    let unsigned: Vec<(Value, Value)> =
        entries.iter().enumerate().filter(|(at, _)| *at != 5 && *at != 6).map(|(_, entry)| entry.clone()).collect();
    let transcript_value = Value::Map(vec![
        (Value::from("entry"), Value::Map(unsigned)),
        (Value::from("signer"), signer.key.value()),
        (Value::from("cosign_keys"), Value::Array(cosigns.iter().map(|cosign| cosign.key.value()).collect())),
    ]);
    let mut transcript = TRANSCRIPT_DOMAIN.to_vec();
    rmpv::encode::write_value(&mut transcript, &transcript_value).map_err(|_| refuse("transcript"))?;
    for signed in std::iter::once(&signer).chain(&cosigns) {
        let verified = match (&signed.key, &signed.signature) {
            (OldKey::Ed25519(key), SignatureBytes::Ed25519(signature)) => VerifyingKey::from_bytes(key)
                .is_ok_and(|key| key.verify_strict(&transcript, &Signature::from_bytes(signature)).is_ok()),
            (OldKey::P256(key), SignatureBytes::P256(signature)) => {
                P256Key::from_sec1_bytes(key).is_ok_and(|key| key.verify(&transcript, signature).is_ok())
            }
            _ => false,
        };
        if !verified {
            return Err(refuse("a signature does not verify over the entry"));
        }
    }
    let op = payload(kind, field(4))?;
    Ok(OldLogEntry { hash: old_log_entry_hash(bytes), seq, signer: signer.key, ts, op })
}

/// The values of a map whose keys are exactly `keys`, in this order (the encoder's order: the bytes were already
/// held to be the encoder's own).
fn ordered<'a, const N: usize>(value: &'a Value, keys: [&str; N], reason: &'static str) -> Result<[&'a Value; N], ImportRefusal> {
    match value {
        Value::Map(entries) if entries.len() == N && entries.iter().zip(keys).all(|((key, _), want)| key.as_str() == Some(want)) => {
            let mut out = [&Value::Nil; N];
            for (slot, (_, value)) in out.iter_mut().zip(entries) {
                *slot = value;
            }
            Ok(out)
        }
        _ => Err(refuse(reason)),
    }
}

/// `decode_op` and `validate_op` for the kinds of [`CHECKED_LOG_KINDS`]; any other kind is refused by its name.
fn payload(kind: &str, op: &Value) -> Result<OldLogOp, ImportRefusal> {
    let shape = "the op's keys are not its kind's keys in the encoder's order";
    let nonzero = |value: &Value| hash(value).and_then(|id| if id == [0; 32] { Err(refuse("an id of the op is zero")) } else { Ok(id) });
    Ok(match kind {
        "genesis" => {
            let [_, device_value, nonce, recovery] = ordered(op, ["kind", "device", "genesis_nonce", "recovery_secret_step"], shape)?;
            let [commitment, outcome] = ordered(recovery, ["commitment", "outcome"], "a genesis's recovery step's keys")?;
            let recovery_saved = match outcome.as_str() {
                Some("saved") => true,
                Some("dismissed") => false,
                _ => return Err(refuse("a recovery step's outcome is saved or dismissed")),
            };
            OldLogOp::Genesis {
                device: root_capable(device(device_value)?)?,
                genesis_nonce: nonzero(nonce)?,
                recovery_commitment: nonzero(commitment)?,
                recovery_saved,
            }
        }
        "slip_revoke" | "slip_consume" => {
            let [_, slip] = ordered(op, ["kind", "slip_id"], shape)?;
            let slip_id = nonzero(slip)?;
            if kind == "slip_revoke" { OldLogOp::SlipRevoke { slip_id } } else { OldLogOp::SlipConsume { slip_id } }
        }
        "slip_grant_revoke" => {
            let [_, grant, receipt] = ordered(op, ["kind", "grant_ref", "membership_receipt"], shape)?;
            let membership_receipt = match receipt {
                Value::Nil => None,
                receipt => Some(lower_hex_id(receipt)?),
            };
            OldLogOp::SlipGrantRevoke { grant: lower_hex_id(grant)?, membership_receipt }
        }
        "removal_archive_consume" => {
            let [_, slip, member] = ordered(op, ["kind", "slip_id", "member"], shape)?;
            OldLogOp::RemovalArchiveConsume { slip_id: nonzero(slip)?, member: lower_hex_id(member)? }
        }
        "enroll_device" => {
            let [_, device_value] = ordered(op, ["kind", "device"], shape)?;
            OldLogOp::EnrollDevice { device: device(device_value)? }
        }
        "revoke_device" => {
            let [_, revoked] = ordered(op, ["kind", "revoked_key"], shape)?;
            OldLogOp::RevokeDevice { key: key(revoked)? }
        }
        "rotate_key" => {
            let [_, old, new] = ordered(op, ["kind", "old_key", "new_device"], shape)?;
            let (old_key, new_device) = (key(old)?, device(new)?);
            if old_key == new_device.key {
                return Err(refuse("a rotation names the same key twice"));
            }
            OldLogOp::RotateKey { old_key, new_device }
        }
        "re_root" => {
            let [_, new] = ordered(op, ["kind", "new_device"], shape)?;
            OldLogOp::ReRoot { new_device: root_capable(device(new)?)? }
        }
        "bind_actor" | "rebind_actor" => {
            let [_, authority_key, actor, class, epoch] =
                ordered(op, ["kind", "authority_key", "actor_ref", "actor_class", "epoch"], shape)?;
            let class = ["human", "agent", "system"]
                .into_iter()
                .find(|known| class.as_str() == Some(known))
                .ok_or_else(|| refuse("an actor class is exactly human, agent or system"))?;
            let epoch = epoch.as_u64().filter(|epoch| *epoch != 0).ok_or_else(|| refuse("an actor epoch is not zero"))?;
            let (key, actor) = (key(authority_key)?, lower_hex_id(actor)?);
            if kind == "bind_actor" {
                OldLogOp::BindActor { key, actor, class, epoch }
            } else {
                OldLogOp::RebindActor { key, actor, class, epoch }
            }
        }
        "revoke_actor" => {
            let [_, authority_key, epoch] = ordered(op, ["kind", "authority_key", "epoch"], shape)?;
            let epoch = epoch.as_u64().filter(|epoch| *epoch != 0).ok_or_else(|| refuse("an actor epoch is not zero"))?;
            OldLogOp::RevokeActor { key: key(authority_key)?, epoch }
        }
        _ => return Err(ImportRefusal::NotCheckedYet(format!("the old signed log's kind {kind}"))),
    })
}

/// An id written as 32 lower hex digits, not a sentinel (`EntityId::from_hex` and `to_hex() == text`).
fn lower_hex_id(value: &Value) -> Result<OldEntityId, ImportRefusal> {
    value
        .as_str()
        .filter(|text| !text.bytes().any(|b| b.is_ascii_uppercase()))
        .and_then(OldEntityId::from_hex_any_case)
        .ok_or_else(|| refuse("an id of the op is not 32 lower hex digits"))
}

/// `decode_key`: `{suite, public_key}`, in this order, nothing else, then [`key_of`].
fn key(value: &Value) -> Result<OldKey, ImportRefusal> {
    let [suite, public_key] = ordered(value, ["suite", "public_key"], "a key's keys are not suite, public_key")?;
    let Value::Binary(bytes) = public_key else {
        return Err(refuse("a key is ed25519 or p256 with binary bytes"));
    };
    key_of(suite.as_str(), bytes)
}

/// `AuthorityKey::validate`: an Ed25519 key that decompresses and is not of small order (such a key verifies
/// signatures anyone can forge), or a P-256 key that is a point of the curve, written in its canonical compressed form.
fn key_of(suite: Option<&str>, bytes: &[u8]) -> Result<OldKey, ImportRefusal> {
    match suite {
        Some("ed25519") => {
            let key: [u8; 32] = bytes.try_into().map_err(|_| refuse("an Ed25519 key is 32 bytes"))?;
            if VerifyingKey::from_bytes(&key).map_or(true, |key| key.is_weak()) {
                return Err(refuse("a key is not a strong Ed25519 point"));
            }
            Ok(OldKey::Ed25519(key))
        }
        Some("p256") => {
            let key: [u8; 33] = bytes.try_into().map_err(|_| refuse("a P-256 key is 33 bytes, compressed"))?;
            let point = P256Key::from_sec1_bytes(&key).map_err(|_| refuse("a P-256 key is not a point of the curve"))?;
            if point.to_encoded_point(true).as_bytes() != key {
                return Err(refuse("a P-256 key is not in its canonical compressed form"));
            }
            Ok(OldKey::P256(key))
        }
        _ => Err(refuse("a key is ed25519 or p256 with binary bytes")),
    }
}

/// `decode_device` with `DeviceAuthority::validate`: a valid key, an attestation of a 1 to 64 byte kind and at most
/// 4096 bytes of evidence, a known tier, roles not zero and within the five defined bits.
fn device(value: &Value) -> Result<OldDevice, ImportRefusal> {
    let [key_value, binding, attestation, tier, roles] =
        ordered(value, ["key", "transport_key_binding", "attestation", "tier", "roles"], "a device's keys")?;
    let [attestation_kind, evidence] = ordered(attestation, ["kind", "evidence"], "an attestation's keys")?;
    let attestation_kind = attestation_kind.as_str().filter(|kind| !kind.is_empty() && kind.len() <= 64);
    let (Some(attestation_kind), Value::Binary(evidence)) = (attestation_kind, evidence) else {
        return Err(refuse("an attestation is a kind of 1 to 64 bytes and binary evidence"));
    };
    if evidence.len() > 4096 {
        return Err(refuse("an attestation's evidence is over 4096 bytes"));
    }
    let tier = ["software", "hardware", "cloud_custodial"]
        .into_iter()
        .find(|known| tier.as_str() == Some(known))
        .ok_or_else(|| refuse("a tier is software, hardware or cloud_custodial"))?;
    let roles = roles.as_u64().and_then(|roles| u16::try_from(roles).ok()).ok_or_else(|| refuse("roles are 16 bits"))?;
    if roles == 0 || roles & !0x1F != 0 {
        return Err(refuse("a device's roles are not zero and within the five defined bits"));
    }
    Ok(OldDevice {
        key: key(key_value)?,
        transport_key_binding: hash(binding)?,
        attestation_kind: attestation_kind.to_owned(),
        attestation_evidence: evidence.clone(),
        tier,
        roles,
    })
}

/// `DeviceAuthority`'s check that a root device holds the owner or the admin role.
fn root_capable(device: OldDevice) -> Result<OldDevice, ImportRefusal> {
    if device.roles & 0x03 == 0 {
        return Err(refuse("a root device holds the owner or the admin role"));
    }
    Ok(device)
}

/// One signature of an entry: its key and its bytes, of the key's suite.
struct Signed {
    key: OldKey,
    signature: SignatureBytes,
}

enum SignatureBytes {
    Ed25519([u8; 64]),
    P256(P256Signature),
}

/// `decode_signature` with `AuthoritySignature::validate`: `{suite, public_key, signature}`, in this order, nothing
/// else; the key as [`key_of`] holds it; 64 bytes for Ed25519; for P-256, 64 raw bytes r || s with s in the low half
/// (a high s is the same signature written twice). A P-256 signature of another length is a passkey's assertion in
/// its envelope: refused by name, not checked yet.
fn signature(value: &Value) -> Result<Signed, ImportRefusal> {
    let Value::Map(entries) = value else {
        return Err(refuse("a signature must be a map"));
    };
    if entries.len() != 3 || entries.iter().zip(SIGNATURE_KEYS).any(|((key, _), want)| key.as_str() != Some(want)) {
        return Err(refuse("a signature's keys are not suite, public_key, signature"));
    }
    let (Value::Binary(key), Value::Binary(signature)) = (&entries[1].1, &entries[2].1) else {
        return Err(refuse("a signature's key and bytes must be binary"));
    };
    let key = key_of(entries[0].1.as_str(), key)?;
    let signature = match key {
        OldKey::Ed25519(_) => SignatureBytes::Ed25519(
            signature.as_slice().try_into().map_err(|_| refuse("an Ed25519 signature is 64 bytes"))?,
        ),
        OldKey::P256(_) if signature.len() != 64 => {
            return Err(ImportRefusal::NotCheckedYet("a passkey assertion of the old signed log".to_owned()));
        }
        OldKey::P256(_) => {
            let signature =
                P256Signature::from_slice(signature).map_err(|_| refuse("a P-256 signature is not two scalars"))?;
            if signature.normalize_s().is_some() {
                return Err(refuse("a P-256 signature's s is not in its low half"));
            }
            SignatureBytes::P256(signature)
        }
    };
    Ok(Signed { key, signature })
}

/// `decode_hash`: 32 binary bytes.
fn hash(value: &Value) -> Result<[u8; 32], ImportRefusal> {
    match value {
        Value::Binary(bytes) => bytes.as_slice().try_into().map_err(|_| refuse("a hash is 32 bytes")),
        _ => Err(refuse("a hash must be binary")),
    }
}
