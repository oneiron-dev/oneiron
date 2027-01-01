//! Read a whole-vault archive (ARCH-0027) into a new folder. The ZIP starts with
//! `manifest.json`, followed by JSONL records and attachments under `files/<blake3>`.
//! The source stays read-only, and [`CEILINGS`] apply before any bytes are written.
//! Intents and jobs remain inert bytes. This crate has no access to a vault or the Gate.

mod archive;
mod claim_body;
mod grant_body;
mod identity;
#[cfg(test)]
mod legacy;
mod refusal;
mod signed_log;

/// The length of an old digest (`DIGEST_LEN` of crates/oneiron-fingerprint/src/lib.rs).
#[cfg(test)]
const DIGEST_LEN: usize = 32;

/// `N` bytes written as exactly `2N` hex digits: lowercase only, or with `either_case` uppercase too. The crate's one
/// reader of hex (a digest in a manifest, a vault id, an old entity id).
pub(crate) fn parse_hex<const N: usize>(text: &str, either_case: bool) -> Option<[u8; N]> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' if either_case => Some(byte - b'A' + 10),
        _ => None,
    };
    if text.len() != 2 * N {
        return None;
    }
    let mut out = [0_u8; N];
    for (at, pair) in text.as_bytes().chunks_exact(2).enumerate() {
        out[at] = (digit(pair[0])? << 4) | digit(pair[1])?;
    }
    Some(out)
}

fn decode_body(
    data: &[u8],
    what: &'static str,
    refuse: fn(&'static str) -> ImportRefusal,
) -> Result<rmpv::Value, ImportRefusal> {
    refusal::over(what, data.len() as u64, CEILINGS.body_bytes)?;
    let mut remaining = data;
    let value = rmpv::decode::read_value(&mut remaining)
        .map_err(|_| refuse("body is not valid MessagePack"))?;
    if !remaining.is_empty() {
        return Err(refuse("trailing bytes after body map"));
    }
    Ok(value)
}

pub use archive::{
    ARCHIVE_FORMAT, ARCHIVE_VERSIONS, CEILINGS, Ceilings, FILES_DIR, MANIFEST_PATH, MemberKind, RECORDS_DIR,
    RecordKind, VerifiedArchive, VerifiedMember, read_archive_into_new_folder,
};
pub use claim_body::{
    OLD_CLAIM_BODY_KEYS, OLD_EDGE_KINDS, OldApproval, OldClaimBody, OldClaimSource, OldClaimSubject,
    OldConfidenceBand, OldEntityId, OldLifecycle, OldVerdictBasis, decode_old_claim_body,
};
pub use grant_body::{
    OLD_GRANT_BODY_KEYS, OLD_GRANT_SCHEMA_VERSION, OldAxis, OldGrantBody, OldGrantScope, OldGrantStatus,
    OldSixAxisScope, decode_old_grant_body,
};
pub use identity::{OldVaultId, check_identity};
pub use refusal::ImportRefusal;
pub use signed_log::{
    CHECKED_LOG_KINDS, OLD_LOG_KINDS, OLD_OWNER_ACT_KINDS, OldDevice, OldKey, OldLogEntry, OldLogOp, OldOwnerAct,
    decode_old_log_entry, old_log_entry_hash,
};

#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod claim_body_tests;
#[cfg(test)]
mod grant_body_tests;
#[cfg(test)]
mod signed_log_tests;
#[cfg(test)]
mod legacy_tests;
