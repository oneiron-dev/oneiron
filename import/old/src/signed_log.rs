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
//! pinned transcript. Then the kind's payload: no kind's payload is checked yet, so every well-formed, well-signed
//! entry is REFUSED by its kind's name ([`ImportRefusal::NotCheckedYet`]), never passed. A P-256 signature is
//! refused by name as well (its verifier is an outside crate this workspace does not hold yet).

use std::io::Cursor;

use ed25519_dalek::{Signature, VerifyingKey};
use rmpv::Value;

use crate::refusal::over;
use crate::{CEILINGS, ImportRefusal};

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

/// The BLAKE3 of one old entry's signed bytes: its hash, by which parents name it (`authority_entry_hash`). For a
/// genesis entry it is the vault's id (`genesis_vault_id`).
pub fn old_log_entry_hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

/// Reads one entry of the old signed log: the frame and its signatures as described above, then its kind's payload.
/// Today every kind's payload is refused by name: `Err(NotCheckedYet("the old signed log's kind <name>"))` is the
/// answer for an entry whose frame and signatures hold, and every other answer names what broke.
pub fn decode_old_log_entry(bytes: &[u8]) -> Result<std::convert::Infallible, ImportRefusal> {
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
    field(2).as_u64().ok_or_else(|| refuse("seq must be a non-negative integer"))?;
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
    field(7).as_u64().ok_or_else(|| refuse("ts must be a non-negative integer"))?;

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
    let mut previous: Option<&[u8; 32]> = None;
    for cosign in &cosigns {
        if cosign.key == signer.key || previous.is_some_and(|previous| previous >= &cosign.key) {
            return Err(refuse("co-signers are not ordered by key, each once, none the signer"));
        }
        previous = Some(&cosign.key);
    }

    // The transcript (`transcript_value`): the entry without its signatures, the signer's key, the co-signers' keys.
    let unsigned: Vec<(Value, Value)> =
        entries.iter().enumerate().filter(|(at, _)| *at != 5 && *at != 6).map(|(_, entry)| entry.clone()).collect();
    let key_value = |key: &[u8; 32]| {
        Value::Map(vec![(Value::from("suite"), Value::from("ed25519")), (Value::from("public_key"), Value::Binary(key.to_vec()))])
    };
    let transcript_value = Value::Map(vec![
        (Value::from("entry"), Value::Map(unsigned)),
        (Value::from("signer"), key_value(&signer.key)),
        (Value::from("cosign_keys"), Value::Array(cosigns.iter().map(|cosign| key_value(&cosign.key)).collect())),
    ]);
    let mut transcript = TRANSCRIPT_DOMAIN.to_vec();
    rmpv::encode::write_value(&mut transcript, &transcript_value).map_err(|_| refuse("transcript"))?;
    for signed in std::iter::once(&signer).chain(&cosigns) {
        let key = VerifyingKey::from_bytes(&signed.key).map_err(|_| refuse("a signing key is not an Ed25519 point"))?;
        if key.is_weak() {
            return Err(refuse("a signing key is of small order"));
        }
        key.verify_strict(&transcript, &Signature::from_bytes(&signed.signature))
            .map_err(|_| refuse("a signature does not verify over the entry"))?;
    }
    Err(ImportRefusal::NotCheckedYet(format!("the old signed log's kind {kind}")))
}

/// One Ed25519 signature of an entry.
struct Signed {
    key: [u8; 32],
    signature: [u8; 64],
}

/// `decode_signature`: `{suite, public_key, signature}`, in this order, nothing else.
fn signature(value: &Value) -> Result<Signed, ImportRefusal> {
    let Value::Map(entries) = value else {
        return Err(refuse("a signature must be a map"));
    };
    if entries.len() != 3 || entries.iter().zip(SIGNATURE_KEYS).any(|((key, _), want)| key.as_str() != Some(want)) {
        return Err(refuse("a signature's keys are not suite, public_key, signature"));
    }
    match entries[0].1.as_str() {
        Some("ed25519") => {}
        Some("p256") => return Err(ImportRefusal::NotCheckedYet("a P-256 signature of the old signed log".to_owned())),
        _ => return Err(refuse("a signature's suite is not ed25519 or p256")),
    }
    let (Value::Binary(key), Value::Binary(signature)) = (&entries[1].1, &entries[2].1) else {
        return Err(refuse("a signature's key and bytes must be binary"));
    };
    Ok(Signed {
        key: key.as_slice().try_into().map_err(|_| refuse("an Ed25519 key is 32 bytes"))?,
        signature: signature.as_slice().try_into().map_err(|_| refuse("an Ed25519 signature is 64 bytes"))?,
    })
}

/// `decode_hash`: 32 binary bytes.
fn hash(value: &Value) -> Result<[u8; 32], ImportRefusal> {
    match value {
        Value::Binary(bytes) => bytes.as_slice().try_into().map_err(|_| refuse("a hash is 32 bytes")),
        _ => Err(refuse("a hash must be binary")),
    }
}
