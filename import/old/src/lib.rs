//! `import-old`: the reader of the bytes today's engine wrote (brief 25, the import edge).
//!
//! A person's old vault comes over through this crate and through nothing else. It takes the pinned whole-vault
//! archive of the old engine (ARCH-0027: one ZIP, `manifest.json` first, one JSONL file per record kind, each
//! attached file once under `files/<blake3>`) and reads it into a NEW folder: every length and count it takes from
//! the archive is held under a ceiling fixed in code ([`CEILINGS`]) before it is used; the whole archive is checked
//! (order, names, lengths, digests, row counts) before one byte is written; the source is opened read-only and never
//! changed; the new folder holds the old bytes as they were (no format is upgraded, in place or on the way).
//!
//! What it can NOT reach: no row of a vault, no Gate, no host, no network, no clock. Nothing it reads is acted on
//! here: an intent or a job inside an old archive stays bytes in the new folder. The join (the Gate's `receive`,
//! the archive piece of `core-replica`) is a later piece and calls this crate's forms like any host would.
//!
//! The old digest recipes ([`legacy`]) are here so that old bytes stay readable; nothing new ever uses them.

mod archive;
mod identity;
mod refusal;

pub use archive::{
    ARCHIVE_FORMAT, ARCHIVE_VERSIONS, CEILINGS, Ceilings, FILES_DIR, MANIFEST_PATH, MemberKind, RECORDS_DIR,
    RecordKind, VerifiedArchive, VerifiedMember, read_archive_into_new_folder,
};
pub use identity::{OldVaultId, check_identity};
pub use refusal::ImportRefusal;

#[cfg(test)]
mod archive_tests;
