//! The identity check: the archive is the vault the person said they bring over.

use crate::{ImportRefusal, VerifiedArchive};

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

/// Holds that `archive` is the vault `expected`.
///
/// Two facts make it: the manifest the archive's members were checked against names `expected`, and the archive's
/// signed genesis hashes to it. The first is checked here: a manifest that names no vault, or another one, is
/// refused. The second needs the genesis entry's payload checked (the old signed log's reader holds every kind's
/// payload as not checked yet), so an archive whose manifest agrees is still refused by that name: this check never
/// passes on the manifest's word alone.
pub fn check_identity(archive: &VerifiedArchive, expected: &OldVaultId) -> Result<(), ImportRefusal> {
    let claimed = archive
        .source_vault
        .as_deref()
        .ok_or_else(|| ImportRefusal::IdentityUnreadable("the manifest names no source vault".to_owned()))?;
    let claimed = OldVaultId::from_hex(claimed)?;
    if claimed != *expected {
        return Err(ImportRefusal::IdentityDisagrees { claimed: claimed.to_hex(), expected: expected.to_hex() });
    }
    Err(ImportRefusal::NotCheckedYet("the vault id derived from the archive's signed genesis".to_owned()))
}
