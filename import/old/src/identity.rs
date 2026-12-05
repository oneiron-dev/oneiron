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
        crate::parse_hex(text, false).map(Self).ok_or_else(|| {
            ImportRefusal::IdentityUnreadable(format!("{} characters, not 64 lowercase hex digits", text.len()))
        })
    }

    /// The 64 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// Holds that `archive` is the vault `expected`, and answers that id.
///
/// Two facts make it: the manifest the archive's members were checked against names `expected`, and the genesis
/// entry the archive KEPT among its rows is a genesis whose frame, signatures and payload hold and whose hash is
/// `expected`. The manifest alone proves nothing (it is unsigned), and no genesis handed in from outside the archive
/// counts. A manifest that names no vault or another one is refused here. What it can NOT do yet: locate the genesis
/// in the kept rows ([`kept_genesis`]); until it can, the answer is [`ImportRefusal::NotCheckedYet`] by name, never
/// an id.
pub fn check_identity(archive: &VerifiedArchive, expected: &OldVaultId) -> Result<OldVaultId, ImportRefusal> {
    let claimed = archive
        .source_vault()
        .ok_or_else(|| ImportRefusal::IdentityUnreadable("the manifest names no source vault".to_owned()))?;
    let claimed = OldVaultId::from_hex(claimed)?;
    if claimed != *expected {
        return Err(ImportRefusal::IdentityDisagrees { claimed: claimed.to_hex(), expected: expected.to_hex() });
    }
    genesis_is(&kept_genesis(archive)?, expected)?;
    Ok(claimed)
}

/// The bytes of the genesis entry among the rows `archive` kept in its folder. NOT LOCATED YET: the old signed log's
/// rows lie in `records/entity/authority_log.jsonl`, each entry as an `ExportBody::MessagePack` value
/// (crates/oneiron/src/serialize/export_value.rs), and reading one back into the entry's exact signed bytes is the
/// next piece. Until then it refuses by name.
fn kept_genesis(_archive: &VerifiedArchive) -> Result<Vec<u8>, ImportRefusal> {
    Err(ImportRefusal::NotCheckedYet("the archive's identity (its genesis among the kept rows)".to_owned()))
}

/// Holds that `genesis` is a genesis entry whose frame, signatures and payload hold and whose hash is `expected`.
pub(crate) fn genesis_is(genesis: &[u8], expected: &OldVaultId) -> Result<(), ImportRefusal> {
    let entry = decode_old_log_entry(genesis)?;
    if !matches!(entry.op, OldLogOp::Genesis { .. }) {
        return Err(ImportRefusal::IdentityUnreadable("the entry kept as the genesis is of another kind".to_owned()));
    }
    if entry.hash != expected.0 {
        return Err(ImportRefusal::IdentityDisagrees { claimed: OldVaultId(entry.hash).to_hex(), expected: expected.to_hex() });
    }
    Ok(())
}
