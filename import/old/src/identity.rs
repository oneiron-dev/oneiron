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

/// Holds that `archive` names the vault `expected` as its source.
///
/// What it proves today: the manifest the archive's members were checked against names `expected`. What it can
/// NOT prove yet: that the archive's signed log has that genesis (the old log's reader, piece 5 of brief 25, derives
/// the id from the genesis entry and this check then compares both).
pub fn check_identity(archive: &VerifiedArchive, expected: &OldVaultId) -> Result<(), ImportRefusal> {
    let _ = (archive, expected);
    Err(ImportRefusal::NotCheckedYet("the identity check".to_owned()))
}
