//! The pinned whole-vault archive of the old engine (ARCH-0027), read into a new folder.
//!
//! The layout, as crates/oneiron-store/src/batch/export/archive_types.rs names it and
//! crates/oneiron/src/batch/export/archive_project.rs writes it: one ZIP; `manifest.json` first; then each record
//! file the manifest lists, in the manifest's order (`records/...jsonl`, one per record kind, one per entity type);
//! then each attached file the manifest lists, in its order (`files/<blake3 hex>`). Every member is deflated.

use std::path::{Path, PathBuf};

use crate::ImportRefusal;

/// The manifest's `format` of the one whole-vault archive shape.
pub const ARCHIVE_FORMAT: &str = "oneiron-vault-archive";
/// The manifest versions this reader reads (crates/oneiron-records/src/batch/export/document_types.rs,
/// `WHOLE_VAULT_DOCUMENT_VERSIONS`).
pub const ARCHIVE_VERSIONS: [u16; 2] = [5, 6];
/// The first member: the manifest.
pub const MANIFEST_PATH: &str = "manifest.json";
/// The folder of the record files.
pub const RECORDS_DIR: &str = "records/";
/// The folder of the attached files.
pub const FILES_DIR: &str = "files/";

/// The ceilings of one read: every length and count the reader takes from an archive is held under one of these
/// before it is used, so a declared size never makes the reader allocate, loop or write past it. Fixed in code:
/// one set for every read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ceilings {
    /// Bytes of the archive file.
    pub archive_bytes: u64,
    /// Members of the ZIP (the manifest, the record files and the attached files together).
    pub members: u64,
    /// Bytes of one member's name.
    pub name_bytes: u64,
    /// Bytes of the manifest, which is read whole.
    pub manifest_bytes: u64,
    /// Bytes of one member, as stored and as read out.
    pub member_bytes: u64,
    /// Bytes of one row of a record file (one line, its newline apart).
    pub row_bytes: u64,
    /// Rows of one record file.
    pub rows: u64,
}

/// The one set of ceilings. A whole vault of today's engine fits under each by a wide margin; a ZIP that declares
/// more is refused before its bytes are read.
pub const CEILINGS: Ceilings = Ceilings {
    archive_bytes: 1 << 40,
    members: 1 << 22,
    name_bytes: 255,
    manifest_bytes: 256 << 20,
    member_bytes: 64 << 30,
    row_bytes: 256 << 20,
    rows: 1 << 32,
};

/// A record file's kind, as the manifest names it (`ArchiveRecordKind` of
/// crates/oneiron-store/src/batch/export/archive_types.rs). Its rows stay the old bytes; this names the file only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Entity,
    Claim,
    Skill,
    Edge,
    Pack,
    AgentPack,
    DerivationEnvelope,
    Run,
    ResultBody,
    SecretCustody,
    EmbeddingSpace,
    SlotBinding,
    EpochFloor,
    SideTable,
    RowBirth,
}

impl RecordKind {
    /// The fixed path of a kind; `None` for [`RecordKind::Entity`], whose files are `records/entity/<type>.jsonl`.
    pub fn fixed_path(self) -> Option<&'static str> {
        Some(match self {
            Self::Entity => return None,
            Self::Claim => "records/entity/claim.jsonl",
            Self::Skill => "records/entity/skill.jsonl",
            Self::Edge => "records/edge.jsonl",
            Self::Pack => "records/pack.jsonl",
            Self::AgentPack => "records/agent_pack.jsonl",
            Self::DerivationEnvelope => "records/derivation_envelope.jsonl",
            Self::Run => "records/run.jsonl",
            Self::ResultBody => "records/result_body.jsonl",
            Self::SecretCustody => "records/secret_custody.jsonl",
            Self::EmbeddingSpace => "records/embedding_space.jsonl",
            Self::SlotBinding => "records/slot_binding.jsonl",
            Self::EpochFloor => "records/epoch_floor.jsonl",
            Self::SideTable => "records/side_table.jsonl",
            Self::RowBirth => "records/row_birth.jsonl",
        })
    }
}

/// What one member of a checked archive is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberKind {
    /// `manifest.json`.
    Manifest,
    /// A record file of this kind; its rows were counted against the manifest.
    Records(RecordKind),
    /// An attached file, named by its BLAKE3.
    File,
}

/// One member as it now lies in the new folder: its name (also its path below the folder), what it is, its length
/// and its BLAKE3, each checked against the manifest (the manifest's own against what was read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedMember {
    pub name: String,
    pub kind: MemberKind,
    pub bytes: u64,
    pub blake3: [u8; 32],
    /// The rows of a record file; `None` for the manifest and an attached file.
    pub rows: Option<u64>,
}

/// An old archive read into a new folder: every member checked, then written there as the old bytes it was.
///
/// What it can NOT do: it holds no handle to a vault and starts nothing. The rows in the folder are old bytes,
/// read later by the readers of each kind; an intent among them is not acted on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedArchive {
    /// The folder this read made; it did not exist before.
    pub folder: PathBuf,
    /// The manifest's version (one of [`ARCHIVE_VERSIONS`]).
    pub manifest_version: u16,
    /// The vault the manifest names as its source (`source_vault.vault_id`), as written.
    pub source_vault: Option<String>,
    /// Every member, in the archive's pinned order.
    pub members: Vec<VerifiedMember>,
}

/// Reads the old archive at `source` into the new folder `destination`.
///
/// `source` is opened read-only and never changed. `destination` must not exist, its parent must, and no folder
/// above it may be a vault's; the importer makes it. The whole archive is checked first (each length and count
/// under [`CEILINGS`], the pinned order, every name, length, digest and row count against the manifest); a
/// refusal there leaves nothing written. Then each member is copied into the folder as it was, its digest checked
/// again as it is written; a member that changed in between removes the folder this call made.
pub fn read_archive_into_new_folder(source: &Path, destination: &Path) -> Result<VerifiedArchive, ImportRefusal> {
    let _ = (source, destination);
    Err(ImportRefusal::NotCheckedYet("the whole-vault archive".to_owned()))
}

/// [`read_archive_into_new_folder`] under `ceilings`: the one body, so that a test can show each ceiling biting at
/// its own value without writing an archive of that size.
pub(crate) fn read_with_ceilings(
    source: &Path,
    destination: &Path,
    ceilings: &Ceilings,
) -> Result<VerifiedArchive, ImportRefusal> {
    let _ = (source, destination, ceilings);
    Err(ImportRefusal::NotCheckedYet("the whole-vault archive".to_owned()))
}
