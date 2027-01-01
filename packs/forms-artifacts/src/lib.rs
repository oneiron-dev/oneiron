//! The forms of the port `artifacts.kind` (an artifact's versions, its units, the carry of a comment, a file made, a
//! tree pinned), and of the reads of a published pointer's tree. Every other crate that sends or reads one names this
//! crate: `pack-artifacts` is the publisher, and no other crate spells a type of it. Postcard, the fields and the
//! cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-artifacts` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The kinds of row `artifacts` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const MANIFEST: Name = Name::new("artifacts.revision.manifest");
    pub const SHARE: Name = Name::new("artifacts.share");
    pub const REVIEW_ANCHOR: Name = Name::new("artifacts.review.anchor");
    pub const REVIEW_PICK: Name = Name::new("artifacts.review.pick");
    pub const REVIEW_BATCH: Name = Name::new("artifacts.review.batch");
    /// A file with no typed body: an Entity of Memory's with no document; its label is the file's name. Also the
    /// file face of every other kind (an export lands as one).
    pub const FILE: Name = Name::new("artifacts.file");
    /// One version of a file: its number, the hash and the length of its bytes (large bytes bound to this row),
    /// the version before, what it was made from. Keyed under its file.
    pub const VERSION: Name = Name::new("artifacts.version");
    /// One row per file, in the versions' table: the greatest number ever given (never used twice).
    pub const NUMBERING: Name = Name::new("artifacts.numbering");
    /// A thread of review: the artifact, the version and the locator it stands on, its state, the task it was
    /// assigned to; when detached, the words it stood on. Keyed under its artifact.
    pub const THREAD: Name = Name::new("artifacts.thread");
    /// One comment of a thread. Keyed under its thread.
    pub const COMMENT: Name = Name::new("artifacts.comment");
    /// A named pointer of an artifact (`published`, `preview`) to one pinned version, with its tier.
    pub const POINTER: Name = Name::new("artifacts.pointer");
    /// The entries a pointer to a tree pins, each by its relative path; the row uses every entry's bytes. Keyed
    /// under its pointer, in the pointers' table.
    pub const POINTER_TREE: Name = Name::new("artifacts.pointer_tree");
}

/// The request of `artifacts.kind.versions`, and the input of `artifacts.versions` and `artifacts.threads`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactAsked {
    pub artifact: RowKey,
}

/// One version of one artifact. The request of `artifacts.kind.units`, `.file` and `.pin`; the input of
/// `artifacts.export`; what a version says it was made from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionAsked {
    pub artifact: RowKey,
    /// At least 1.
    pub version: u64,
}

/// One version as `artifacts.kind.versions` and `artifacts.versions` answer it (the answer is a `Vec` of these,
/// ascending by number).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSeen {
    /// Never used twice for one artifact.
    pub number: u64,
    /// The hash that names the version's bytes (a tree's: the hash its kind names the tree by).
    pub hash: BlobHash,
    /// The length of its bytes.
    pub bytes: u64,
    /// The version before it (the one it was made against); none for the first.
    pub before: Option<u64>,
    /// The artifact and version it was made from, for an export or a sealed copy; none for an upload.
    pub made_from: Option<VersionAsked>,
    /// The name it is exported under and its media type.
    pub name: String,
    pub media_type: String,
    /// Archived: kept, out of the head's line, restorable.
    pub archived: bool,
    /// Who wrote it and when, by the Gate's stamp.
    pub writer: Id,
    pub written: Moment,
}

/// The body of an `artifacts.version` row, at [`version_key`]. The stamp says who and when. A pack that hears
/// [`kinds::VERSION`] reads it, where every reader of its act may read the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionRow {
    pub number: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    pub before: Option<u64>,
    pub made_from: Option<VersionAsked>,
    pub name: String,
    pub media_type: String,
    pub archived: bool,
}

/// The key of one version of a file: the file's stored id, then `/v/` and the number as 8 bytes, big-endian. The rule
/// is the contract's, for every pack that keeps files: the core finds the version a person's face shows by it.
pub fn version_key(file: Id, number: u64) -> RowKey {
    core_pack_api::file_version_key(kinds::VERSION, file, number)
}

/// One unit of a version, as `artifacts.kind.units` answers it (the answer is a `Vec` of these, in the order of the
/// body): its locator in the kind's own form and, where the unit has words, its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub locator: Vec<u8>,
    pub text: Option<String>,
}

/// The request of `artifacts.kind.carry`: where does the unit `locator` names at version `from` stand at `to`?
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryAsked {
    pub artifact: RowKey,
    pub from: u64,
    pub to: u64,
    pub locator: Vec<u8>,
    /// At most this many offers for a detached locator.
    pub max_offers: u32,
}

/// The answer of `artifacts.kind.carry`. A filler moves a locator only on proof, never by a guess.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Carried {
    /// The same locator names the same unit at `to`.
    Kept,
    /// The unit stands at this locator at `to`.
    Moved { locator: Vec<u8> },
    /// The unit is not at `to`: the words it had at `from` (none where the unit has no words), and the places at
    /// `to` where exactly those words stand, for a person to pick from.
    Detached {
        text: Option<String>,
        offers: Vec<Vec<u8>>,
    },
}

/// The answer of `artifacts.kind.file`: one version as a file, whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMade {
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// The answer of `artifacts.kind.pin`: what a pointer to this version pins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pinned {
    /// One file.
    File { hash: BlobHash, bytes: u64 },
    /// A tree of files, each by its relative path.
    Tree { entries: Vec<TreeEntry> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    pub path: String,
    pub hash: BlobHash,
    pub bytes: u64,
}

/// The locator of a plain text file, as `artifacts`' own filler reads and answers it: a half-open span in
/// characters of the decoded text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpan {
    pub start: u64,
    pub end: u64,
}

/// A pointer's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Pointer {
    Published,
    Preview,
}

/// `artifacts.unpublish`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerNamed {
    pub artifact: RowKey,
    pub pointer: Pointer,
}

/// Where `artifacts.tree.read` finds the tree: the one a named pointer pins, or the one a version pins under the
/// first of the published pointer and the preview that pins that version. Either way only for a reader the
/// pointer's tier lets through now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeAt {
    Version(u64),
    Pointer(Pointer),
}

/// `artifacts.tree.read`: a stretch of the entry at `path` (`len` none: to the end).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeReadAsked {
    pub artifact: RowKey,
    pub at: TreeAt,
    pub path: String,
    pub from: u64,
    pub len: Option<u64>,
    /// Optional wire encoding for `EntryRead`: `"raw"` (default) or `"base64"`.
    pub encoding: Option<String>,
    /// Optional HTTP-style `If-None-Match` ETag for zero-I/O 304 short-circuiting.
    pub if_none_match: Option<String>,
}

impl Serialize for TreeReadAsked {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra =
                usize::from(self.encoding.is_some()) + usize::from(self.if_none_match.is_some());
            let mut s = to.serialize_struct("TreeReadAsked", 5 + extra)?;
            s.serialize_field("artifact", &self.artifact)?;
            s.serialize_field("at", &self.at)?;
            s.serialize_field("path", &self.path)?;
            s.serialize_field("from", &self.from)?;
            s.serialize_field("len", &self.len)?;
            if self.encoding.is_some() {
                s.serialize_field("encoding", &self.encoding)?;
            }
            if self.if_none_match.is_some() {
                s.serialize_field("if_none_match", &self.if_none_match)?;
            }
            s.end()
        } else {
            let tail = if self.if_none_match.is_some() {
                2
            } else if self.encoding.is_some() {
                1
            } else {
                0
            };
            let mut s = to.serialize_struct("TreeReadAsked", 5 + tail)?;
            s.serialize_field("artifact", &self.artifact)?;
            s.serialize_field("at", &self.at)?;
            s.serialize_field("path", &self.path)?;
            s.serialize_field("from", &self.from)?;
            s.serialize_field("len", &self.len)?;
            if tail >= 1 {
                s.serialize_field("encoding", &self.encoding)?;
            }
            if tail >= 2 {
                s.serialize_field("if_none_match", &self.if_none_match)?;
            }
            s.end()
        }
    }
}

impl<'de> Deserialize<'de> for TreeReadAsked {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "TreeReadAsked")]
            struct Human {
                artifact: RowKey,
                at: TreeAt,
                path: String,
                from: u64,
                len: Option<u64>,
                #[serde(default)]
                encoding: Option<String>,
                #[serde(default)]
                if_none_match: Option<String>,
            }
            let h = Human::deserialize(from)?;
            Ok(Self {
                artifact: h.artifact,
                at: h.at,
                path: h.path,
                from: h.from,
                len: h.len,
                encoding: h.encoding,
                if_none_match: h.if_none_match,
            })
        } else {
            #[derive(Deserialize)]
            struct Wire {
                artifact: RowKey,
                at: TreeAt,
                path: String,
                from: u64,
                len: Option<u64>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                encoding: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                if_none_match: Option<String>,
            }
            let w = Wire::deserialize(from)?;
            Ok(Self {
                artifact: w.artifact,
                at: w.at,
                path: w.path,
                from: w.from,
                len: w.len,
                encoding: w.encoding,
                if_none_match: w.if_none_match,
            })
        }
    }
}

/// What `artifacts.tree.read` answers: the version the tree is of, the entry's path, the hash and the length of the
/// WHOLE entry, and the stretch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryRead {
    pub version: u64,
    pub path: String,
    pub hash: BlobHash,
    pub total: u64,
    pub bytes: Vec<u8>,
    /// Populated instead of `bytes` when `TreeReadAsked.encoding == Some("base64")`.
    pub bytes_b64: Option<String>,
    /// `Some(true)` when `if_none_match` matched the content ETag (no blob read performed).
    pub not_modified: Option<bool>,
    /// Strong content-addressed ETag (`"<blake3>"` or `"<blake3>:<from>-<end>"`).
    pub etag: Option<String>,
    /// HTTP-style cache directive (`immutable` for pinned versions, `private, no-cache` for mutable pointers).
    pub cache_control: Option<String>,
}

impl Serialize for EntryRead {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra = usize::from(self.bytes_b64.is_some())
                + usize::from(self.not_modified.is_some())
                + usize::from(self.etag.is_some())
                + usize::from(self.cache_control.is_some());
            let mut s = to.serialize_struct("EntryRead", 5 + extra)?;
            s.serialize_field("version", &self.version)?;
            s.serialize_field("path", &self.path)?;
            s.serialize_field("hash", &self.hash)?;
            s.serialize_field("total", &self.total)?;
            s.serialize_field("bytes", &self.bytes)?;
            if self.bytes_b64.is_some() {
                s.serialize_field("bytes_b64", &self.bytes_b64)?;
            }
            if self.not_modified.is_some() {
                s.serialize_field("not_modified", &self.not_modified)?;
            }
            if self.etag.is_some() {
                s.serialize_field("etag", &self.etag)?;
            }
            if self.cache_control.is_some() {
                s.serialize_field("cache_control", &self.cache_control)?;
            }
            s.end()
        } else {
            let tail = if self.cache_control.is_some() {
                4
            } else if self.etag.is_some() {
                3
            } else if self.not_modified.is_some() {
                2
            } else if self.bytes_b64.is_some() {
                1
            } else {
                0
            };
            let mut s = to.serialize_struct("EntryRead", 5 + tail)?;
            s.serialize_field("version", &self.version)?;
            s.serialize_field("path", &self.path)?;
            s.serialize_field("hash", &self.hash)?;
            s.serialize_field("total", &self.total)?;
            s.serialize_field("bytes", &self.bytes)?;
            if tail >= 1 {
                s.serialize_field("bytes_b64", &self.bytes_b64)?;
            }
            if tail >= 2 {
                s.serialize_field("not_modified", &self.not_modified)?;
            }
            if tail >= 3 {
                s.serialize_field("etag", &self.etag)?;
            }
            if tail >= 4 {
                s.serialize_field("cache_control", &self.cache_control)?;
            }
            s.end()
        }
    }
}

impl<'de> Deserialize<'de> for EntryRead {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "EntryRead")]
            struct Human {
                version: u64,
                path: String,
                hash: BlobHash,
                total: u64,
                bytes: Vec<u8>,
                #[serde(default)]
                bytes_b64: Option<String>,
                #[serde(default)]
                not_modified: Option<bool>,
                #[serde(default)]
                etag: Option<String>,
                #[serde(default)]
                cache_control: Option<String>,
            }
            let h = Human::deserialize(from)?;
            Ok(Self {
                version: h.version,
                path: h.path,
                hash: h.hash,
                total: h.total,
                bytes: h.bytes,
                bytes_b64: h.bytes_b64,
                not_modified: h.not_modified,
                etag: h.etag,
                cache_control: h.cache_control,
            })
        } else {
            #[derive(Deserialize)]
            struct Wire {
                version: u64,
                path: String,
                hash: BlobHash,
                total: u64,
                bytes: Vec<u8>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                bytes_b64: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                not_modified: Option<bool>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                etag: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                cache_control: Option<String>,
            }
            let w = Wire::deserialize(from)?;
            Ok(Self {
                version: w.version,
                path: w.path,
                hash: w.hash,
                total: w.total,
                bytes: w.bytes,
                bytes_b64: w.bytes_b64,
                not_modified: w.not_modified,
                etag: w.etag,
                cache_control: w.cache_control,
            })
        }
    }
}

/// What `artifacts.admits` answers for a pointer (`PointerNamed`): whether its tier lets the proved actor of the
/// call through now. A pointer that is not there is `false`, as a pointer that lets this actor through not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admission {
    pub admitted: bool,
}

/// One block of a version, as the kind reads it: a paragraph, a visible HTML block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// The block's address in its version (the locator names it).
    pub id: String,
    /// The id the producer wrote into the file, when it wrote one.
    pub producer_id: Option<String>,
    /// The block's text.
    pub text: String,
}

/// Immutable companion to one file version. Blocks are in export order and keep the
/// producer's original addresses, not addresses assigned during review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionManifest {
    pub file: Id,
    pub version: u64,
    pub producer: Id,
    pub code_digest: BlobHash,
    pub schema_digest: BlobHash,
    pub export_digest: BlobHash,
    pub blocks: Vec<Block>,
    pub replacements: Vec<Replacement>,
    pub clean: bool,
    /// The first revision in this unbroken run of the same meaning.
    pub semantic_revision: u64,
    pub meaning_hash: BlobHash,
    pub display_hash: BlobHash,
}

/// A producer's explicit replacement of an original block, not a text guess.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replacement {
    pub original_revision: u64,
    pub original_block: String,
    pub target_block: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerPolicy {
    /// Safe default Live Preview: serves the latest `clean == true` revision as clean
    /// versions land (never serves `clean == false` drafts).
    Preview,
    /// Follows the clean `Pointer::Published` pointer (requires `clean == true`).
    Published,
    /// Pinned to a single immutable revision number.
    Pin(u64),
    /// Explicit per-share opt-in Live Draft: serves live head including `clean == false`
    /// in-progress edits.
    LiveDraft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShareScope {
    Private,
    Circle,
    External,
}

/// Captured once from a real span of a revision, never from the caller's copy of the words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchoredQuote {
    pub thread: Id,
    pub original_revision: u64,
    pub producer: Id,
    pub block_id: String,
    pub producer_id: Option<String>,
    pub span: TextSpan,
    pub quote: String,
    pub prefix: String,
    pub suffix: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryStage {
    Kept,
    Moved,
    Replaced,
    ExactQuote,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryDisposition {
    Placed {
        stage: CarryStage,
        block_id: String,
        span: TextSpan,
    },
    Ambiguous,
    Detached,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryReport {
    pub kept: u64,
    pub moved: u64,
    pub replaced: u64,
    pub exact_quote: u64,
    pub ambiguous: Vec<Id>,
    pub detached: Vec<Id>,
    pub anchors: Vec<(AnchoredQuote, CarryDisposition)>,
}

/// The exact revision a review decision was made against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewBasis {
    pub file: Id,
    pub version: u64,
    pub semantic_revision: u64,
    pub meaning_hash: BlobHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPick {
    pub id: Id,
    pub reviewer: Id,
    pub basis: ReviewBasis,
    pub display_hash: BlobHash,
    pub thread: Id,
    pub decision: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettleMode {
    Live,
    Draft,
}

/// Frozen delta, including the decisions as they stood, not mutable pick slots.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewBatch {
    pub id: Id,
    pub basis: ReviewBasis,
    pub sender: Id,
    pub recipients: Vec<Id>,
    pub picks: Vec<ReviewPick>,
    pub mode: SettleMode,
}

/// One durable wake per (frozen batch, recipient). Dispatch reads fields by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewBatchDelivery {
    pub contract: String,
    pub delivery_id: Id,
    pub batch: RowKey,
    pub sender: Id,
    pub recipient: Id,
}

/// Relative HTTP prefix for content-addressed binary artifact media delivery.
pub const MEDIA_ENDPOINT_PREFIX: &str = "/media/v1/artifacts";

/// Version of derivative bytes and their validators. Originals are content-addressed directly.
pub const MEDIA_DERIVATIVE_CACHE_VERSION: u32 = 2;

/// Output image format for a media derivative.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MediaFormat {
    Webp,
    Avif,
    Original,
}

impl MediaFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Original => "original",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Original => "bin",
        }
    }

    pub fn mime_type(self, original_mime: &str) -> &str {
        match self {
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
            Self::Original => original_mime,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("webp") {
            Some(Self::Webp)
        } else if raw.eq_ignore_ascii_case("avif") {
            Some(Self::Avif)
        } else if raw.eq_ignore_ascii_case("original") {
            Some(Self::Original)
        } else {
            None
        }
    }
}

/// Target size variant for a media derivative.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MediaVariant {
    Thumb,
    Preview,
    Full,
}

impl MediaVariant {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Preview => "preview",
            Self::Full => "full",
        }
    }

    pub const fn default_max_width(self) -> Option<u32> {
        match self {
            Self::Thumb => Some(320),
            Self::Preview => Some(1280),
            Self::Full => None,
        }
    }

    pub const fn default_max_height(self) -> Option<u32> {
        match self {
            Self::Thumb => Some(320),
            Self::Preview => Some(1280),
            Self::Full => None,
        }
    }

    pub const fn default_quality(self) -> u8 {
        match self {
            Self::Thumb => 75,
            Self::Preview => 82,
            Self::Full => 90,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("thumb") {
            Some(Self::Thumb)
        } else if raw.eq_ignore_ascii_case("preview") {
            Some(Self::Preview)
        } else if raw.eq_ignore_ascii_case("full") {
            Some(Self::Full)
        } else {
            None
        }
    }
}

/// Declarative descriptor for one content-addressed media derivative variant.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MediaDerivativeSpec {
    pub variant: MediaVariant,
    pub format: MediaFormat,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub quality: Option<u8>,
}

impl MediaDerivativeSpec {
    pub fn for_variant(variant: MediaVariant, format: MediaFormat) -> Self {
        Self {
            variant,
            format,
            max_width: variant.default_max_width(),
            max_height: variant.default_max_height(),
            quality: Some(variant.default_quality()),
        }
    }

    pub fn original() -> Self {
        Self {
            variant: MediaVariant::Full,
            format: MediaFormat::Original,
            max_width: None,
            max_height: None,
            quality: None,
        }
    }

    pub fn effective_max_width(&self) -> Option<u32> {
        self.max_width.or_else(|| self.variant.default_max_width())
    }

    pub fn effective_max_height(&self) -> Option<u32> {
        self.max_height
            .or_else(|| self.variant.default_max_height())
    }

    pub fn effective_quality(&self) -> u8 {
        self.quality
            .unwrap_or_else(|| self.variant.default_quality())
    }

    /// Strong immutable ETag for `blob_hash` under this derivative specification.
    pub fn etag(&self, blob_hash: &BlobHash) -> String {
        self.etag_with_version(blob_hash, MEDIA_DERIVATIVE_CACHE_VERSION)
    }

    /// Strong ETag for a specific transcoder cache version.
    pub fn etag_with_version(&self, blob_hash: &BlobHash, version: u32) -> String {
        let hex = blob_hash.to_hex();
        let w = self.effective_max_width();
        let h = self.effective_max_height();
        if self.variant == MediaVariant::Full
            && self.format == MediaFormat::Original
            && w.is_none()
            && h.is_none()
        {
            format!("\"blake3:{hex}:full:original\"")
        } else {
            format!(
                "\"blake3:{hex}:{}:{}:w{}:h{}:q{}:v{version}\"",
                self.variant.as_str(),
                self.format.as_str(),
                w.unwrap_or(0),
                h.unwrap_or(0),
                self.effective_quality(),
            )
        }
    }

    /// Query fragment appending this derivative's parameters to [`ArtifactMediaRef::media_path`].
    pub fn query_params(&self) -> String {
        let mut out = format!(
            "variant={}&format={}",
            self.variant.as_str(),
            self.format.as_str()
        );
        if let Some(w) = self.effective_max_width() {
            out.push_str(&format!("&w={w}"));
        }
        if let Some(h) = self.effective_max_height() {
            out.push_str(&format!("&h={h}"));
        }
        if let Some(q) = self.quality {
            out.push_str(&format!("&q={q}"));
        }
        out
    }
}

/// Zero-JSON-array binary media handle returned by `artifacts.read` with `encoding = "media_ref"`.
/// Carries content-addressed metadata, probed pixel dimensions, strong immutable `ETag`, and the
/// binary HTTP endpoint path (`media_path`) that re-verifies caller Gate access on every request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactMediaRef {
    pub artifact: RowKey,
    pub version: u64,
    pub blob_hash: BlobHash,
    pub name: String,
    pub mime: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub byte_len: u64,
    pub etag: String,
    pub media_path: String,
    pub derivatives: Vec<MediaDerivativeSpec>,
}

/// Strong immutable `ETag` for an artifact blob, optionally specialized to one derivative spec.
pub fn artifact_media_etag(blob_hash: &BlobHash, spec: Option<&MediaDerivativeSpec>) -> String {
    match spec {
        Some(spec) => spec.etag(blob_hash),
        None => MediaDerivativeSpec::original().etag(blob_hash),
    }
}

/// Relative binary HTTP path binding `blob_hash` to its Gate-authorized `artifact` row and
/// `version` for O(1) live authorization checks at the HTTP media endpoint.
pub fn artifact_media_path(artifact: &RowKey, version: u64, blob_hash: &BlobHash) -> String {
    let key_hex = core_pack_api::base::hex::encode(&artifact.key);
    format!(
        "{MEDIA_ENDPOINT_PREFIX}/{}?artifact={}:{key_hex}&version={version}",
        blob_hash.to_hex(),
        artifact.table.as_str(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_derivative_etags_change_with_the_transcoder_version() {
        let hash = BlobHash::of(b"photo");
        let hex = hash.to_hex();
        let original = MediaDerivativeSpec::original();
        let thumb = MediaDerivativeSpec::for_variant(MediaVariant::Thumb, MediaFormat::Webp);
        assert_eq!(
            original.etag(&hash),
            format!("\"blake3:{hex}:full:original\"")
        );
        assert_eq!(original.etag_with_version(&hash, 3), original.etag(&hash));
        assert_eq!(
            thumb.etag(&hash),
            format!("\"blake3:{hex}:thumb:webp:w320:h320:q75:v2\"")
        );
        assert_eq!(
            thumb.etag_with_version(&hash, 3),
            format!("\"blake3:{hex}:thumb:webp:w320:h320:q75:v3\"")
        );
    }
}
