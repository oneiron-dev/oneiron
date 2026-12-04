//! The identity check: the archive is the vault the person said they bring over.

use crate::{ImportRefusal, OldLogOp, VerifiedArchive, decode_old_log_entry};

/// An old vault's id: the 32 bytes of BLAKE3 over its signed genesis entry
/// (crates/oneiron-authority/src/authority/log_entry_op.rs, `genesis_vault_id`). Written in an archive's manifest
/// (`source_vault.vault_id`) as 64 lowercase hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OldVaultId(pub [u8; 32]);

impl OldVaultId {
    /// Reads 64 lowercase hex digits, and nothing else.
    pub fn from_hex(text: &str) -> Result<Self, ImportRefusal> {
        let refuse = || ImportRefusal::IdentityUnreadable(format!("{} characters, not 64 lowercase hex digits", text.len()));
        if text.len() != 64 {
            return Err(refuse());
        }
        let mut id = [0_u8; 32];
        for (at, pair) in text.as_bytes().chunks_exact(2).enumerate() {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                _ => None,
            };
            id[at] = (digit(pair[0]).ok_or_else(refuse)? << 4) | digit(pair[1]).ok_or_else(refuse)?;
        }
        Ok(Self(id))
    }

    /// The 64 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// Holds that `archive` is the vault `expected`, and answers that id.
///
/// Two facts make it, both checked here: the manifest the archive's members were checked against names `expected`,
/// and `genesis`, the bytes of the archive's first signed log entry, is a genesis whose frame, signatures and payload
/// hold and whose hash is `expected`. A manifest that names no vault or another one, or a genesis that is not one or
/// hashes to another id, is refused. What it can NOT do yet: find the genesis inside the archive (the reader of the
/// archive's signed log rows comes with the join); the caller hands the bytes in.
pub fn check_identity(
    archive: &VerifiedArchive,
    expected: &OldVaultId,
    genesis: &[u8],
) -> Result<OldVaultId, ImportRefusal> {
    let claimed = archive
        .source_vault
        .as_deref()
        .ok_or_else(|| ImportRefusal::IdentityUnreadable("the manifest names no source vault".to_owned()))?;
    let claimed = OldVaultId::from_hex(claimed)?;
    if claimed != *expected {
        return Err(ImportRefusal::IdentityDisagrees { claimed: claimed.to_hex(), expected: expected.to_hex() });
    }
    let entry = decode_old_log_entry(genesis)?;
    if !matches!(entry.op, OldLogOp::Genesis { .. }) {
        return Err(ImportRefusal::IdentityUnreadable("the entry handed in as the genesis is of another kind".to_owned()));
    }
    if entry.hash != expected.0 {
        return Err(ImportRefusal::IdentityDisagrees { claimed: OldVaultId(entry.hash).to_hex(), expected: expected.to_hex() });
    }
    Ok(claimed)
}
