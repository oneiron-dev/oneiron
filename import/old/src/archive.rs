//! The pinned whole-vault archive of the old engine (ARCH-0027), read into a new folder.
//!
//! The layout, as crates/oneiron-store/src/batch/export/archive_types.rs names it and
//! crates/oneiron/src/batch/export/archive_project.rs writes it: one ZIP; `manifest.json` first; then each record
//! file the manifest lists, in the manifest's order (`records/...jsonl`, one per record kind, one per entity type);
//! then each attached file the manifest lists, in its order (`files/<blake3 hex>`). Every member is deflated.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};

use serde::de::IgnoredAny;
use zip::{CompressionMethod, ZipArchive};

use crate::ImportRefusal;
use crate::refusal::over;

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
    /// Bytes of one old body decoded whole (a claim body, a Grant body, an entry of the signed log). A MessagePack
    /// value takes at least one byte, so a body under this ceiling decodes into at most as many values.
    pub body_bytes: u64,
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
    body_bytes: 4 << 20,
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
    read_with_ceilings(source, destination, &CEILINGS)
}

/// [`read_archive_into_new_folder`] under `ceilings`: the one body, so that a test can show each ceiling biting at
/// its own value without writing an archive of that size.
pub(crate) fn read_with_ceilings(
    source: &Path,
    destination: &Path,
    ceilings: &Ceilings,
) -> Result<VerifiedArchive, ImportRefusal> {
    check_destination(destination)?;
    let file = File::open(source).map_err(|error| ImportRefusal::Unreadable(error.to_string()))?;
    let length = file.metadata().map_err(|error| ImportRefusal::Unreadable(error.to_string()))?.len();
    over("the archive's bytes", length, ceilings.archive_bytes)?;
    let (mut zip, checked) = check_archive(BufReader::with_capacity(CHUNK, file), ceilings)?;
    copy_into_new_folder(&mut zip, &checked.members, destination)?;
    Ok(VerifiedArchive {
        folder: destination.to_path_buf(),
        manifest_version: checked.manifest_version,
        source_vault: checked.source_vault,
        members: checked.members,
    })
}

/// The files that mark a folder as a vault's: the new Store's format file and its writer's lock
/// (core/core-store/src/files.rs, `FORMAT_FILE` and `WRITER_LOCK_FILE`).
const VAULT_FOLDER_MARKERS: [&str; 2] = ["oneiron.format", "oneiron.writer.lock"];

/// The bytes one read or write moves at a time.
const CHUNK: usize = 64 * 1024;

/// The destination does not exist, its parent does, and neither the parent nor any folder above it is a vault's.
fn check_destination(destination: &Path) -> Result<(), ImportRefusal> {
    if destination.symlink_metadata().is_ok() {
        return Err(ImportRefusal::DestinationExists(destination.to_path_buf()));
    }
    let parent = destination.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent =
        parent.canonicalize().map_err(|_| ImportRefusal::DestinationParentMissing(parent.to_path_buf()))?;
    for folder in parent.ancestors() {
        for marker in VAULT_FOLDER_MARKERS {
            if folder.join(marker).symlink_metadata().is_ok() {
                return Err(ImportRefusal::DestinationInsideVault {
                    destination: destination.to_path_buf(),
                    vault: folder.to_path_buf(),
                    marker,
                });
            }
        }
    }
    Ok(())
}

/// The manifest's keys as the old reader held them (`WholeVaultDocumentManifest` of
/// crates/oneiron/src/batch/export/document_types.rs: no unknown key, no key twice, every key that has no default).
/// This reader reads the member index (`records`, `files`), the format and the source vault; the other values are
/// held as present and well-formed JSON only, and stay the old bytes in the new folder for the readers of each kind.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // the IgnoredAny fields: present, never read here
struct Manifest {
    manifest_version: u16,
    format: String,
    serializer: IgnoredAny,
    secrets_nulled: bool,
    source_vault: SourceVault,
    storage: IgnoredAny,
    import_omissions: IgnoredAny,
    import_refusals: IgnoredAny,
    bundle_omissions: IgnoredAny,
    source_boundaries: IgnoredAny,
    records: Vec<RecordFile>,
    files: Vec<AttachedFile>,
    diary_holds: IgnoredAny,
    secrets_included: bool,
    fold_only_secrets: IgnoredAny,
    embedding_setup_withheld: IgnoredAny,
    side_rows_withheld: IgnoredAny,
    #[serde(default)]
    side_table_omissions: Option<IgnoredAny>,
    #[serde(default)]
    current_identity_topology_events: Option<IgnoredAny>,
    #[serde(default)]
    provenance: Option<IgnoredAny>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // exported_at: present, never read here
struct SourceVault {
    vault_id: Option<String>,
    exported_at: u64,
}

/// `ArchiveRecordFile` of crates/oneiron-store/src/batch/export/archive_types.rs.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordFile {
    path: String,
    kind: RecordKind,
    rows: u64,
    bytes: u64,
    blake3: String,
}

/// `ArchiveFile` of the same file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachedFile {
    blake3: String,
    bytes: u64,
}

/// What the manifest says one member must be.
struct Listed {
    name: String,
    kind: MemberKind,
    bytes: u64,
    blake3: Option<[u8; 32]>,
    rows: Option<u64>,
}

/// The archive once every member is checked against its manifest; nothing written yet.
struct Checked {
    manifest_version: u16,
    source_vault: Option<String>,
    members: Vec<VerifiedMember>,
}

/// Whether `name` is a path the pinned archive may hold: the manifest, `records/<word>.jsonl`,
/// `records/entity/<word>.jsonl` (a word of lowercase letters, digits, `_` and `-`), or `files/<64 lowercase hex>`.
/// Each such name is also a safe relative path below the new folder.
fn layout_path(name: &str) -> bool {
    let word = |text: &str| !text.is_empty() && text.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'));
    if name == MANIFEST_PATH {
        return true;
    }
    if let Some(rest) = name.strip_prefix(RECORDS_DIR) {
        return match rest.strip_suffix(".jsonl").map(|stem| stem.split_once('/')) {
            Some(None) => word(&rest[..rest.len() - ".jsonl".len()]),
            Some(Some(("entity", kind))) => word(kind),
            _ => false,
        };
    }
    name.strip_prefix(FILES_DIR).is_some_and(|hex| parse_hex(hex).is_some())
}

/// 64 lowercase hex digits as 32 bytes.
fn parse_hex(text: &str) -> Option<[u8; 32]> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    if text.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (at, pair) in text.as_bytes().chunks_exact(2).enumerate() {
        out[at] = (digit(pair[0])? << 4) | digit(pair[1])?;
    }
    Some(out)
}

fn broken(name: &str, error: impl std::fmt::Display) -> ImportRefusal {
    ImportRefusal::NotAWholeZip(format!("the member {name:?}: {error}"))
}

/// Pass one: the directory, the manifest and every member's bytes, each against its ceiling and the manifest.
/// Writes nothing.
fn check_archive<R: Read + Seek>(source: R, ceilings: &Ceilings) -> Result<(ZipArchive<R>, Checked), ImportRefusal> {
    let mut zip = ZipArchive::new(source).map_err(|error| ImportRefusal::NotAWholeZip(error.to_string()))?;
    if zip.offset() != 0 {
        return Err(ImportRefusal::NotAWholeZip(format!("{} bytes stand before the first member", zip.offset())));
    }
    over("the archive's members", zip.len() as u64, ceilings.members)?;

    // The directory: each member's name, method, sizes and place. The members lie one after another from the
    // first byte, and the directory starts where the last one ends: no byte hides between them.
    let mut found: Vec<(String, u64)> = Vec::with_capacity(zip.len());
    let mut seen = BTreeSet::new();
    let mut next_header = 0_u64;
    for index in 0..zip.len() {
        let member = zip.by_index_raw(index).map_err(|error| ImportRefusal::NotAWholeZip(error.to_string()))?;
        over("a member's name", member.name_raw().len() as u64, ceilings.name_bytes)?;
        let name = member.name().to_owned();
        if !layout_path(&name) {
            return Err(ImportRefusal::PathRefused(name));
        }
        if !matches!(member.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) {
            return Err(ImportRefusal::MethodRefused(name));
        }
        over("a member's bytes", member.size(), ceilings.member_bytes)?;
        over("a member's stored bytes", member.compressed_size(), ceilings.member_bytes)?;
        if member.header_start() != next_header {
            return Err(broken(&name, "it does not start where the member before it ends"));
        }
        next_header = member.data_start().checked_add(member.compressed_size()).ok_or_else(|| broken(&name, "its end"))?;
        let size = member.size();
        drop(member);
        if !seen.insert(name.clone()) {
            return Err(ImportRefusal::MemberTwice(name));
        }
        found.push((name, size));
    }
    if !zip.is_empty() {
        let first = zip.by_index_raw(0).map_err(|error| ImportRefusal::NotAWholeZip(error.to_string()))?;
        if first.central_header_start() != next_header {
            return Err(ImportRefusal::NotAWholeZip("bytes stand between the last member and the directory".into()));
        }
    }

    // The manifest, first, read whole under its ceiling.
    let manifest_size = match found.first() {
        Some((name, size)) if name == MANIFEST_PATH => *size,
        other => {
            return Err(ImportRefusal::OutOfOrder {
                position: 0,
                expected: MANIFEST_PATH.to_owned(),
                found: other.map_or_else(|| "no member".to_owned(), |(name, _)| name.clone()),
            });
        }
    };
    over("the manifest's bytes", manifest_size, ceilings.manifest_bytes)?;
    let mut manifest_bytes = Vec::new();
    zip.by_index(0)
        .map_err(|error| broken(MANIFEST_PATH, error))?
        .take(manifest_size + 1)
        .read_to_end(&mut manifest_bytes)
        .map_err(|error| broken(MANIFEST_PATH, error))?;
    if manifest_bytes.len() as u64 != manifest_size {
        return Err(ImportRefusal::Disagrees { name: MANIFEST_PATH.to_owned(), what: "length" });
    }
    let manifest: Manifest =
        serde_json::from_slice(&manifest_bytes).map_err(|error| ImportRefusal::ManifestRefused(error.to_string()))?;
    if manifest.format != ARCHIVE_FORMAT || !ARCHIVE_VERSIONS.contains(&manifest.manifest_version) {
        return Err(ImportRefusal::FormatUnknown { format: manifest.format, version: manifest.manifest_version });
    }
    over("the manifest's members", 1 + manifest.records.len() as u64 + manifest.files.len() as u64, ceilings.members)?;

    // What each member must be, in the pinned order.
    let mut listed = Vec::with_capacity(1 + manifest.records.len() + manifest.files.len());
    listed.push(Listed {
        name: MANIFEST_PATH.to_owned(),
        kind: MemberKind::Manifest,
        bytes: manifest_size,
        blake3: None,
        rows: None,
    });
    for record in &manifest.records {
        let at_its_path = match record.kind.fixed_path() {
            Some(path) => record.path == path,
            None => {
                record.path.starts_with("records/entity/")
                    && layout_path(&record.path)
                    && RecordKind::Claim.fixed_path() != Some(record.path.as_str())
                    && RecordKind::Skill.fixed_path() != Some(record.path.as_str())
            }
        };
        if !at_its_path {
            return Err(ImportRefusal::ManifestRefused(format!(
                "the record file {:?} is not at the path of its kind {:?}",
                record.path, record.kind
            )));
        }
        over("a record file's bytes", record.bytes, ceilings.member_bytes)?;
        over("a record file's rows", record.rows, ceilings.rows)?;
        let blake3 = parse_hex(&record.blake3)
            .ok_or_else(|| ImportRefusal::ManifestRefused(format!("the digest of {:?} is not 64 hex digits", record.path)))?;
        listed.push(Listed {
            name: record.path.clone(),
            kind: MemberKind::Records(record.kind),
            bytes: record.bytes,
            blake3: Some(blake3),
            rows: Some(record.rows),
        });
    }
    for file in &manifest.files {
        let blake3 = parse_hex(&file.blake3)
            .ok_or_else(|| ImportRefusal::ManifestRefused("an attached file's digest is not 64 hex digits".into()))?;
        over("an attached file's bytes", file.bytes, ceilings.member_bytes)?;
        listed.push(Listed {
            name: format!("{FILES_DIR}{}", file.blake3),
            kind: MemberKind::File,
            bytes: file.bytes,
            blake3: Some(blake3),
            rows: None,
        });
    }
    let mut names = BTreeSet::new();
    for entry in &listed {
        if !names.insert(entry.name.as_str()) {
            return Err(ImportRefusal::ManifestRefused(format!("{:?} is listed twice", entry.name)));
        }
    }

    // The archive holds exactly the listed members, in the listed order.
    for position in 0..found.len().max(listed.len()) {
        let (here, want) = (found.get(position).map(|(name, _)| name), listed.get(position).map(|entry| &entry.name));
        match (here, want) {
            (Some(here), Some(want)) if here == want => {}
            (Some(here), _) if !names.contains(here.as_str()) => return Err(ImportRefusal::NotListed(here.clone())),
            (_, Some(want)) if !seen.contains(want) => return Err(ImportRefusal::ListedButAbsent(want.clone())),
            (here, want) => {
                return Err(ImportRefusal::OutOfOrder {
                    position: position as u64,
                    expected: want.cloned().unwrap_or_default(),
                    found: here.cloned().unwrap_or_default(),
                });
            }
        }
    }

    // Every member's bytes, read once in a stream: length, digest, rows.
    let mut members = Vec::with_capacity(listed.len());
    for (index, entry) in listed.into_iter().enumerate() {
        if found[index].1 != entry.bytes {
            return Err(ImportRefusal::Disagrees { name: entry.name, what: "length" });
        }
        let measured = if index == 0 {
            Measured { bytes: manifest_size, blake3: *blake3::hash(&manifest_bytes).as_bytes(), rows: 0 }
        } else {
            let rows = matches!(entry.kind, MemberKind::Records(_)).then_some(ceilings.row_bytes);
            measure(&mut zip, index, &entry.name, entry.bytes, rows, &mut |_| Ok(()))?
        };
        if measured.bytes != entry.bytes {
            return Err(ImportRefusal::Disagrees { name: entry.name, what: "length" });
        }
        if entry.blake3.is_some_and(|blake3| blake3 != measured.blake3) {
            return Err(ImportRefusal::Disagrees { name: entry.name, what: "digest" });
        }
        if entry.rows.is_some_and(|rows| rows != measured.rows) {
            return Err(ImportRefusal::Disagrees { name: entry.name, what: "row count" });
        }
        members.push(VerifiedMember {
            name: entry.name,
            kind: entry.kind,
            bytes: measured.bytes,
            blake3: measured.blake3,
            rows: entry.rows,
        });
    }
    Ok((
        zip,
        Checked { manifest_version: manifest.manifest_version, source_vault: manifest.source_vault.vault_id, members },
    ))
}

/// One member's bytes as read: their length, BLAKE3 and (for a record file) rows.
struct Measured {
    bytes: u64,
    blake3: [u8; 32],
    rows: u64,
}

/// Streams the member at `index` through `sink`, reading at most `bytes + 1` bytes. With `row_bytes`, the member is
/// a record file: each row ends in a newline (the last one too) and is at most `row_bytes` long.
fn measure<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    index: usize,
    name: &str,
    bytes: u64,
    row_bytes: Option<u64>,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), ImportRefusal>,
) -> Result<Measured, ImportRefusal> {
    let mut member = zip.by_index(index).map_err(|error| broken(name, error))?.take(bytes.saturating_add(1));
    let mut hasher = blake3::Hasher::new();
    let mut chunk = vec![0_u8; CHUNK];
    let (mut read, mut rows, mut row) = (0_u64, 0_u64, 0_u64);
    loop {
        let count = match member.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(broken(name, error)),
        };
        let part = &chunk[..count];
        if let Some(ceiling) = row_bytes {
            for byte in part {
                if *byte == b'\n' {
                    rows += 1;
                    row = 0;
                } else {
                    row += 1;
                    over("a row's bytes", row, ceiling)?;
                }
            }
        }
        hasher.update(part);
        sink(part)?;
        read += count as u64;
    }
    if row_bytes.is_some() && row != 0 {
        return Err(ImportRefusal::Disagrees { name: name.to_owned(), what: "end of the last row" });
    }
    Ok(Measured { bytes: read, blake3: *hasher.finalize().as_bytes(), rows })
}

/// Pass two: makes the folder and writes each checked member into it as the bytes it was, its digest checked again
/// as it is written. On any fault the folder this call made is removed. The folder and every file in it are its
/// owner's alone (0700 and 0600 on unix, as core-secret keeps its keystore): an owner's archive carries the values of
/// its secrets (`records/secret_custody.jsonl`).
fn copy_into_new_folder<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    members: &[VerifiedMember],
    destination: &Path,
) -> Result<(), ImportRefusal> {
    private_folder(destination, false).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => ImportRefusal::DestinationExists(destination.to_path_buf()),
        _ => ImportRefusal::WriteFailed(error.to_string()),
    })?;
    let written = members.iter().enumerate().try_for_each(|(index, member)| {
        let path = destination.join(&member.name);
        let write_failed = |error: std::io::Error| ImportRefusal::WriteFailed(format!("{}: {error}", member.name));
        if let Some(folder) = path.parent().filter(|folder| !folder.exists()) {
            private_folder(folder, true).map_err(write_failed)?;
        }
        let mut file = private_file(&path).map_err(write_failed)?;
        let rows = matches!(member.kind, MemberKind::Records(_)).then_some(u64::MAX);
        let again = measure(zip, index, &member.name, member.bytes, rows, &mut |part| {
            file.write_all(part).map_err(write_failed)
        })?;
        if again.bytes != member.bytes || again.blake3 != member.blake3 {
            return Err(ImportRefusal::SourceChanged(member.name.clone()));
        }
        file.flush().map_err(write_failed)
    });
    if let Err(refusal) = written {
        let _ = std::fs::remove_dir_all(destination);
        return Err(refusal);
    }
    Ok(())
}

/// Makes a folder only its owner can enter; `recursive` makes the folders above it too, the same way.
fn private_folder(path: &Path, recursive: bool) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Makes a new file only its owner can read; an existing file is refused.
fn private_file(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
