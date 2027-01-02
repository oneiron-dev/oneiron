//! The pack's forms: the arguments inside the core's frame (`ActInput::args`), each verb's output, the requests and
//! answers of the port `artifacts.kind`, and the bodies of its rows. All are postcard, fields in the order written
//! here. Those a filler of the port or another caller names are written once, in the crate `forms-artifacts`.
//!
//! An ARTIFACT is named by the key of its row ([`RowKey`]): a file of this pack is
//! `RowKey::by_id(TABLE_ENTITY, file)`, another kind's artifact is that kind's own row. A LOCATOR is bytes in the
//! kind's own form; this pack never reads one, it hands it to the kind's filler. A plain text file's locator is the
//! postcard form of [`TextSpan`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The forms other packs write or read: the port `artifacts.kind`, and the reads of a published tree.
pub use forms_artifacts::{
    Admission, AnchoredQuote, ArtifactAsked, ArtifactMediaRef, Block, Carried, CarryAsked,
    CarryDisposition, CarryReport, CarryStage, EntryRead, FileMade, MediaDerivativeSpec,
    MediaFormat, MediaVariant, Pinned, Pointer, PointerNamed, PointerPolicy, Replacement,
    ReviewBasis, ReviewBatch, ReviewBatchDelivery, ReviewPick, RevisionManifest, SettleMode,
    ShareScope, TextSpan, TreeAt, TreeEntry, TreeReadAsked, Unit, VersionAsked, VersionRow,
    VersionSeen,
};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const REVISE: Name = Name::new("artifacts.form.revise");
    pub const REVISED: Name = Name::new("artifacts.form.revised");
    pub const MANIFEST: Name = Name::new("artifacts.form.manifest");
    pub const SHARE: Name = Name::new("artifacts.form.share");
    pub const SHARED: Name = Name::new("artifacts.form.shared");
    pub const PAGE_READ: Name = Name::new("artifacts.form.page_read");
    pub const REVIEW_VIEW: Name = Name::new("artifacts.form.review_view");
    pub const PICK_ASKED: Name = Name::new("artifacts.form.pick_asked");
    pub const REVIEW_PICK: Name = Name::new("artifacts.form.review_pick");
    pub const SETTLE: Name = Name::new("artifacts.form.settle");
    pub const REVIEW_BATCH: Name = Name::new("artifacts.form.review_batch");
    pub const DELIVER: Name = Name::new("artifacts.form.deliver");
    pub const DELIVERIES: Name = Name::new("artifacts.form.deliveries");
    pub const ARTIFACT_ASKED: Name = Name::new("artifacts.form.artifact_asked");
    pub const VERSION_ASKED: Name = Name::new("artifacts.form.version_asked");
    pub const VERSIONS: Name = Name::new("artifacts.form.versions");
    pub const UNITS: Name = Name::new("artifacts.form.units");
    pub const CARRY_ASKED: Name = Name::new("artifacts.form.carry_asked");
    pub const CARRIED: Name = Name::new("artifacts.form.carried");
    pub const FILE_MADE: Name = Name::new("artifacts.form.file_made");
    pub const PINNED: Name = Name::new("artifacts.form.pinned");
    pub const LIST_ASKED: Name = Name::new("artifacts.form.list_asked");
    pub const FILES: Name = Name::new("artifacts.form.files");
    pub const READ_ASKED: Name = Name::new("artifacts.form.read_asked");
    pub const BYTES_READ: Name = Name::new("artifacts.form.bytes_read");
    pub const DATA_SET_ARGS: Name = Name::new("artifacts.form.data_set_args");
    pub const DATA_SLOT_SEEN: Name = Name::new("artifacts.form.data_slot_seen");
    pub const DATA_GET_ARGS: Name = Name::new("artifacts.form.data_get_args");
    pub const DATA_SLOT_FOUND: Name = Name::new("artifacts.form.data_slot_found");
    pub const DATA_LIST_ARGS: Name = Name::new("artifacts.form.data_list_args");
    pub const DATA_SLOT_LIST: Name = Name::new("artifacts.form.data_slot_list");
    pub const BROADCAST_ARGS: Name = Name::new("artifacts.form.broadcast_args");
    pub const BROADCAST_ACK: Name = Name::new("artifacts.form.broadcast_ack");
    pub const PRESENCE_ARGS: Name = Name::new("artifacts.form.presence_args");
    pub const PRESENCE_READ: Name = Name::new("artifacts.form.presence_read");
    pub const THREADS: Name = Name::new("artifacts.form.threads");
    pub const UPLOAD: Name = Name::new("artifacts.form.upload");
    pub const UPLOADED: Name = Name::new("artifacts.form.uploaded");
    pub const UPLOAD_CHUNK: Name = Name::new("artifacts.form.upload_chunk");
    pub const UPLOAD_CHUNKED: Name = Name::new("artifacts.form.upload_chunked");
    pub const FILE_VERSION: Name = Name::new("artifacts.form.file_version");
    pub const COMMENT_ASKED: Name = Name::new("artifacts.form.comment_asked");
    pub const COMMENTED: Name = Name::new("artifacts.form.commented");
    pub const THREAD_NAMED: Name = Name::new("artifacts.form.thread_named");
    pub const THREAD_STATE: Name = Name::new("artifacts.form.thread_state");
    pub const ASSIGN: Name = Name::new("artifacts.form.assign");
    pub const ASSIGNED: Name = Name::new("artifacts.form.assigned");
    pub const CARRY_THREAD: Name = Name::new("artifacts.form.carry_thread");
    pub const THREAD_CARRIED: Name = Name::new("artifacts.form.thread_carried");
    /// The answer of `artifacts.thread.brief`: a `String`.
    pub const BRIEFING: Name = Name::new("artifacts.form.briefing");
    pub const PUBLISH: Name = Name::new("artifacts.form.publish");
    pub const REPOINT: Name = Name::new("artifacts.form.repoint");
    pub const POINTER_NAMED: Name = Name::new("artifacts.form.pointer_named");
    pub const POINTED: Name = Name::new("artifacts.form.pointed");
    pub const SERVE: Name = Name::new("artifacts.form.serve");
    pub const ENTRY_ASKED: Name = Name::new("artifacts.form.entry_asked");
    pub const ENTRY_MADE: Name = Name::new("artifacts.form.entry_made");
    pub const TREE_READ_ASKED: Name = Name::new("artifacts.form.tree_read_asked");
    pub const ENTRY_READ: Name = Name::new("artifacts.form.entry_read");
    pub const ADMISSION: Name = Name::new("artifacts.form.admission");
}

// ---------------------------------------------------------------------------------------------------------------
// The port `artifacts.kind`: what a filler is asked and what it answers
// ---------------------------------------------------------------------------------------------------------------

/// The request of `artifacts.kind.entry`: the entry at `path` of the tree that version `version` pins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryAsked {
    pub artifact: RowKey,
    pub version: u64,
    pub path: String,
}

/// The answer of `artifacts.kind.entry`: the entry's bytes, whole. Their hash and length are the ones the `pin`
/// operation names for that path, or the answer is refused `artifacts.filler_unreadable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryMade {
    pub bytes: Vec<u8>,
}

// ---------------------------------------------------------------------------------------------------------------
// The verbs
// ---------------------------------------------------------------------------------------------------------------

/// `artifacts.list`: the files at the call's place, in key order, after `after`, at most `count`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListAsked {
    pub after: Option<Id>,
    pub count: u32,
}

/// One file as `artifacts.list` answers it (the answer is a `Vec` of these).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSeen {
    pub file: Id,
    pub name: String,
    /// The greatest version that is not archived; none when every version is archived.
    pub head: Option<u64>,
}

/// `artifacts.read`: a stretch of one version's bytes (`version` none: the head; `len` none: to the end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAsked {
    pub artifact: RowKey,
    pub version: Option<u64>,
    pub from: u64,
    pub len: Option<u64>,
    /// Omitted on the original wire. Postcard needs an explicit tail reader at end of input.
    #[serde(default)]
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "core_pack_api::room_binding::read_tail"
    )]
    pub encoding: Option<String>,
}

/// What `artifacts.read`, `artifacts.serve`, and `artifacts.page.read` answer: the stretch, and what names the whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BytesRead {
    pub version: u64,
    /// The hash and the length of the WHOLE of the version's bytes.
    pub hash: BlobHash,
    pub total: u64,
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
    pub bytes_b64: Option<String>,
    /// `Some(true)` when `if_none_match` matched the content ETag (no blob read performed).
    pub not_modified: Option<bool>,
    /// Strong content-addressed ETag (`"<blake3>"` or `"<blake3>:<from>-<end>"`).
    pub etag: Option<String>,
    /// HTTP-style cache directive (`immutable` for pinned versions, `private, no-cache` for mutable heads/pointers).
    pub cache_control: Option<String>,
    /// Whole-blob descriptor only for `artifacts.read` with `encoding = "media_ref"`.
    pub media_ref: Option<ArtifactMediaRef>,
}

impl Serialize for BytesRead {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra = usize::from(self.bytes_b64.is_some())
                + usize::from(self.not_modified.is_some())
                + usize::from(self.etag.is_some())
                + usize::from(self.cache_control.is_some())
                + usize::from(self.media_ref.is_some());
            let mut s = to.serialize_struct("BytesRead", 6 + extra)?;
            s.serialize_field("version", &self.version)?;
            s.serialize_field("hash", &self.hash)?;
            s.serialize_field("total", &self.total)?;
            s.serialize_field("name", &self.name)?;
            s.serialize_field("media_type", &self.media_type)?;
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
            if self.media_ref.is_some() {
                s.serialize_field("media_ref", &self.media_ref)?;
            }
            s.end()
        } else {
            let tail = if self.media_ref.is_some() {
                5
            } else if self.cache_control.is_some() {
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
            let mut s = to.serialize_struct("BytesRead", 6 + tail)?;
            s.serialize_field("version", &self.version)?;
            s.serialize_field("hash", &self.hash)?;
            s.serialize_field("total", &self.total)?;
            s.serialize_field("name", &self.name)?;
            s.serialize_field("media_type", &self.media_type)?;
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
            if tail >= 5 {
                s.serialize_field("media_ref", &self.media_ref)?;
            }
            s.end()
        }
    }
}

impl<'de> Deserialize<'de> for BytesRead {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "BytesRead")]
            struct Human {
                version: u64,
                hash: BlobHash,
                total: u64,
                name: String,
                media_type: String,
                bytes: Vec<u8>,
                #[serde(default)]
                bytes_b64: Option<String>,
                #[serde(default)]
                not_modified: Option<bool>,
                #[serde(default)]
                etag: Option<String>,
                #[serde(default)]
                cache_control: Option<String>,
                #[serde(default)]
                media_ref: Option<ArtifactMediaRef>,
            }
            let h = Human::deserialize(from)?;
            Ok(Self {
                version: h.version,
                hash: h.hash,
                total: h.total,
                name: h.name,
                media_type: h.media_type,
                bytes: h.bytes,
                bytes_b64: h.bytes_b64,
                not_modified: h.not_modified,
                etag: h.etag,
                cache_control: h.cache_control,
                media_ref: h.media_ref,
            })
        } else {
            #[derive(Deserialize)]
            struct Wire {
                version: u64,
                hash: BlobHash,
                total: u64,
                name: String,
                media_type: String,
                bytes: Vec<u8>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                bytes_b64: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                not_modified: Option<bool>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                etag: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                cache_control: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                media_ref: Option<ArtifactMediaRef>,
            }
            let w = Wire::deserialize(from)?;
            Ok(Self {
                version: w.version,
                hash: w.hash,
                total: w.total,
                name: w.name,
                media_type: w.media_type,
                bytes: w.bytes,
                bytes_b64: w.bytes_b64,
                not_modified: w.not_modified,
                etag: w.etag,
                cache_control: w.cache_control,
                media_ref: w.media_ref,
            })
        }
    }
}

/// `artifacts.data.set`: compare with revision zero to create only, or omit for an unconditional set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSetArgs {
    pub artifact: RowKey,
    pub slot: String,
    pub value_json: String,
    pub expect_rev: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataGetArgs {
    pub artifact: RowKey,
    pub slot: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataListArgs {
    pub artifact: RowKey,
}

/// The current value of a slot, both in its row and as returned to a reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSlotSeen {
    pub artifact: RowKey,
    pub slot: String,
    pub rev: u64,
    pub updated_at: Moment,
    pub updated_by: Id,
    pub value_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSlotList {
    pub slots: Vec<DataSlotSeen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroadcastArgs {
    pub artifact: RowKey,
    pub channel: String,
    pub payload_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroadcastAck {
    pub artifact: RowKey,
    pub channel: String,
    pub seq: u64,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceArgs {
    pub artifact: RowKey,
    pub channel: Option<String>,
    /// Only signals strictly newer than this sequence number.
    pub since_seq: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EphemeralSignal {
    pub artifact: RowKey,
    pub channel: String,
    pub seq: u64,
    pub at: Moment,
    pub payload_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceRead {
    pub signals: Vec<EphemeralSignal>,
    /// Latest sequence for this artifact at the call's place, even when the filter matches nothing.
    pub latest_seq: u64,
}

/// `artifacts.upload`: a new file (`file` none) or a new version of one. Bytes equal to the head's are no new
/// version: the head answers. The bytes come in `bytes` or in `bytes_b64`, never in both; neither is an empty file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub file: Option<Id>,
    pub name: String,
    pub media_type: String,
    #[serde(default)]
    pub bytes: Vec<u8>,
    /// The version this one was made against when that is not the head (a fork); none: the head.
    pub fork_from: Option<u64>,
    /// What it was made from, for a copy of another artifact's version (a sealed file, a render).
    pub made_from: Option<VersionAsked>,
    /// The bytes as standard base64. Omitted on the original wire, as [`ReadAsked::encoding`] is.
    #[serde(default)]
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "core_pack_api::room_binding::read_tail"
    )]
    pub bytes_b64: Option<String>,
}

/// What `artifacts.upload`, `artifacts.copy` and `artifacts.export` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    pub file: Id,
    pub version: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    /// False when the bytes were the head's own and no version was written.
    pub new_version: bool,
}

/// `artifacts.upload_chunk`: one piece of an upload that comes over several calls. With no `upload_id` the call opens
/// an upload (at `offset` 0); with one it goes on with it, for the same caller at the same place. What the file is
/// (`file`, `name`, `media_type`, `fork_from`, `made_from`, as in [`Upload`]) and the two digests are read by the call
/// that says `finish`; that call writes ONE version of the whole.
// Every field is on the postcard wire, `bytes_b64` too: a field left out before others would shift them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadChunk {
    #[serde(default)]
    pub upload_id: Option<Id>,
    /// Where this piece begins: exactly where the upload stands.
    #[serde(default)]
    pub offset: u64,
    /// The piece, here or in `bytes_b64`, never in both. An empty piece keeps the upload open.
    #[serde(default)]
    pub bytes: Vec<u8>,
    #[serde(default)]
    pub bytes_b64: Option<String>,
    /// This piece is the last: keep the whole as a version.
    #[serde(default)]
    pub finish: bool,
    /// Drop the upload and its bytes. The call carries no piece.
    #[serde(default)]
    pub cancel: bool,
    #[serde(default)]
    pub file: Option<Id>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub media_type: Option<String>,
    #[serde(default)]
    pub fork_from: Option<u64>,
    #[serde(default)]
    pub made_from: Option<VersionAsked>,
    /// The digest the whole must have: 64 hex digits of either case.
    #[serde(default)]
    pub expected_blake3: Option<String>,
    #[serde(default)]
    pub expected_sha256: Option<String>,
    /// The length of the whole: no piece may pass it, and the last must reach it.
    #[serde(default)]
    pub expected_bytes: Option<u64>,
}

/// What `artifacts.upload_chunk` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadChunked {
    pub upload_id: Id,
    /// Where the next piece begins; after `finish` the length of the whole, after `cancel` 0.
    pub offset: u64,
    /// The upload is over: finished or cancelled.
    pub done: bool,
    pub cancelled: bool,
    /// What the finished upload was kept as.
    pub uploaded: Option<Uploaded>,
}

/// `artifacts.version.archive` and `artifacts.version.restore`, and what they answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileVersion {
    pub file: Id,
    pub version: u64,
}

/// Where a comment goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentOn {
    /// A new thread on this unit of this version.
    NewThread { version: u64, locator: Vec<u8> },
    /// One more comment of this thread.
    Thread(Id),
    /// A block-relative scalar span in an immutable page revision.
    Quote {
        version: u64,
        block_id: String,
        span: TextSpan,
    },
}

/// `artifacts.comment`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentAsked {
    pub artifact: RowKey,
    pub on: CommentOn,
    pub text: String,
}

/// What `artifacts.comment` answers, and the input and answer of `artifacts.comment.remove` and of its restore.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commented {
    pub artifact: RowKey,
    pub thread: Id,
    pub comment: Id,
}

/// `artifacts.thread.resolve` and `artifacts.thread.reopen`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadNamed {
    pub artifact: RowKey,
    pub thread: Id,
}

/// How a thread stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadStatus {
    Open,
    Resolved,
}

/// What `artifacts.thread.resolve` and `.reopen` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadState {
    pub thread: Id,
    pub status: ThreadStatus,
}

/// `artifacts.thread.assign`: record the task the caller made for this thread (none: take the record away).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assign {
    pub artifact: RowKey,
    pub thread: Id,
    pub task: Option<Id>,
}

/// What `artifacts.thread.assign` answers: the task now, and the one before (an undo assigns that one again).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assigned {
    pub thread: Id,
    pub task: Option<Id>,
    pub before: Option<Id>,
}

/// `artifacts.thread.carry`: carry the thread to version `to`. `pick`: for a detached thread, the offered place a
/// person picked (a locator at the version the thread was detached at).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryThread {
    pub artifact: RowKey,
    pub thread: Id,
    pub to: u64,
    pub pick: Option<Vec<u8>>,
}

/// Where a thread stands after a carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    /// On a unit of `version`.
    Attached,
    /// On no unit of `version`: it keeps its words and its task, and offers places.
    Detached,
}

/// What `artifacts.thread.carry` answers: ids and states, no words (the words are read with `artifacts.threads`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadCarried {
    pub thread: Id,
    pub version: u64,
    pub anchor: Anchor,
    /// True when the locator changed.
    pub moved: bool,
    /// How many places a detached thread is offered.
    pub offers: u32,
}

/// One comment as `artifacts.threads` answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentSeen {
    pub comment: Id,
    pub text: String,
    pub writer: Id,
    pub written: Moment,
}

/// One thread as `artifacts.threads` answers it (the answer is a `Vec` of these).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSeen {
    pub thread: Id,
    /// The version it stands on (attached) or was detached at.
    pub version: u64,
    pub anchor: Anchor,
    /// Its locator at `version`; for a detached thread, the last locator it had.
    pub locator: Vec<u8>,
    pub status: ThreadStatus,
    pub task: Option<Id>,
    /// For a detached thread: the words it stood on, and the places offered at `version`.
    pub detached_text: Option<String>,
    pub offers: Vec<Vec<u8>>,
    /// Oldest first.
    pub comments: Vec<CommentSeen>,
}

/// Who a pointer is served to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tier {
    /// Its publisher alone.
    Private,
    /// The people the publish named in its frame (`ActInput::audience`).
    Named,
    /// Whoever may act at the pointer's place.
    PlaceMembers,
    /// Whoever holds the link. Not built: the core gives no such audience yet.
    Link,
    /// Anyone. Not built: the core gives no such audience yet.
    Public,
}

/// `artifacts.publish`: point `pointer` of the artifact at `version` (`tier` none: the Setting
/// `artifacts.publish.tier`). The people of the tier `Named` are the frame's audience. The frame of a call that
/// may be held names in `ActInput::binds` every row its pointer is made from: the version's row
/// ([`crate::version_key`] for a file of this pack), the artifact's row and the pointer's ([`crate::pointer_key`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publish {
    pub artifact: RowKey,
    pub version: u64,
    pub pointer: Pointer,
    pub tier: Option<Tier>,
}

/// `artifacts.repoint`: move a pointer that stands to another existing version, expecting the version it names now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repoint {
    pub artifact: RowKey,
    pub pointer: Pointer,
    pub expected: u64,
    pub version: u64,
}

/// What `artifacts.publish`, `artifacts.repoint` and `artifacts.unpublish` answer: the pointer, the version it
/// names now (none after an unpublish) and the one it named before (none for a first publish).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pointed {
    pub artifact: RowKey,
    pub pointer: Pointer,
    pub version: Option<u64>,
    pub before: Option<u64>,
}

/// `artifacts.serve`: a stretch of what a pointer pins, judged again at every call (`len` none: to the end).
/// `path`: empty for a pinned file; a tree's relative path is not built. `link`: a link's token, for the link tier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Serve {
    pub artifact: RowKey,
    pub pointer: Pointer,
    pub link: Option<String>,
    pub path: String,
    pub from: u64,
    pub len: Option<u64>,
    /// Optional wire encoding: `"raw"` (default) or `"base64"`.
    pub encoding: Option<String>,
    /// Optional HTTP-style `If-None-Match` ETag for zero-I/O 304 short-circuiting.
    pub if_none_match: Option<String>,
}

impl Serialize for Serve {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra =
                usize::from(self.encoding.is_some()) + usize::from(self.if_none_match.is_some());
            let mut s = to.serialize_struct("Serve", 6 + extra)?;
            s.serialize_field("artifact", &self.artifact)?;
            s.serialize_field("pointer", &self.pointer)?;
            s.serialize_field("link", &self.link)?;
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
            let mut s = to.serialize_struct("Serve", 6 + tail)?;
            s.serialize_field("artifact", &self.artifact)?;
            s.serialize_field("pointer", &self.pointer)?;
            s.serialize_field("link", &self.link)?;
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

impl<'de> Deserialize<'de> for Serve {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "Serve")]
            struct Human {
                artifact: RowKey,
                pointer: Pointer,
                link: Option<String>,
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
                pointer: h.pointer,
                link: h.link,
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
                pointer: Pointer,
                link: Option<String>,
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
                pointer: w.pointer,
                link: w.link,
                path: w.path,
                from: w.from,
                len: w.len,
                encoding: w.encoding,
                if_none_match: w.if_none_match,
            })
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------------------------------------------

/// The body of an `artifacts.numbering` row, at `<file id>/n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberingRow {
    /// The greatest number ever given to a version of the file.
    pub high_water: u64,
}

/// A paired desktop page. The producer supplies the two build digests and the
/// meaning hash. The pack derives identity, export and display hashes itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revise {
    /// None creates a file; subsequent edits name that file and the observed head.
    pub previous: Option<FileVersion>,
    pub name: String,
    pub blocks: Vec<Block>,
    pub replacements: Vec<Replacement>,
    pub code_digest: BlobHash,
    pub schema_digest: BlobHash,
    pub meaning_hash: BlobHash,
    pub clean: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revised {
    pub manifest: RevisionManifest,
    pub carry: CarryReport,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub file: Id,
    pub scope: ShareScope,
    /// None seeds the policy at creation, never on a reader's machine.
    pub policy: Option<PointerPolicy>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    pub file: Id,
    pub share: Id,
    pub scope: ShareScope,
    pub policy: PointerPolicy,
    pub publisher: Id,
    pub named: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRead {
    pub file: Id,
    /// None is the desk, not an external link.
    pub share: Option<Id>,
    /// Optional byte offset for range streaming (defaults to `0`).
    pub from: Option<u64>,
    /// Optional byte length for range streaming (`None` reads to the end).
    pub len: Option<u64>,
    /// Optional wire encoding: `"raw"` (default) or `"base64"`.
    pub encoding: Option<String>,
    /// Optional HTTP-style `If-None-Match` ETag for zero-I/O 304 short-circuiting.
    pub if_none_match: Option<String>,
}

impl Serialize for PageRead {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra = usize::from(self.from.is_some())
                + usize::from(self.len.is_some())
                + usize::from(self.encoding.is_some())
                + usize::from(self.if_none_match.is_some());
            let mut s = to.serialize_struct("PageRead", 2 + extra)?;
            s.serialize_field("file", &self.file)?;
            s.serialize_field("share", &self.share)?;
            if self.from.is_some() {
                s.serialize_field("from", &self.from)?;
            }
            if self.len.is_some() {
                s.serialize_field("len", &self.len)?;
            }
            if self.encoding.is_some() {
                s.serialize_field("encoding", &self.encoding)?;
            }
            if self.if_none_match.is_some() {
                s.serialize_field("if_none_match", &self.if_none_match)?;
            }
            s.end()
        } else {
            let tail = if self.if_none_match.is_some() {
                4
            } else if self.encoding.is_some() {
                3
            } else if self.len.is_some() {
                2
            } else if self.from.is_some() {
                1
            } else {
                0
            };
            let mut s = to.serialize_struct("PageRead", 2 + tail)?;
            s.serialize_field("file", &self.file)?;
            s.serialize_field("share", &self.share)?;
            if tail >= 1 {
                s.serialize_field("from", &self.from)?;
            }
            if tail >= 2 {
                s.serialize_field("len", &self.len)?;
            }
            if tail >= 3 {
                s.serialize_field("encoding", &self.encoding)?;
            }
            if tail >= 4 {
                s.serialize_field("if_none_match", &self.if_none_match)?;
            }
            s.end()
        }
    }
}

impl<'de> Deserialize<'de> for PageRead {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "PageRead")]
            struct Human {
                file: Id,
                share: Option<Id>,
                #[serde(default)]
                from: Option<u64>,
                #[serde(default)]
                len: Option<u64>,
                #[serde(default)]
                encoding: Option<String>,
                #[serde(default)]
                if_none_match: Option<String>,
            }
            let h = Human::deserialize(from)?;
            Ok(Self {
                file: h.file,
                share: h.share,
                from: h.from,
                len: h.len,
                encoding: h.encoding,
                if_none_match: h.if_none_match,
            })
        } else {
            #[derive(Deserialize)]
            struct Wire {
                file: Id,
                share: Option<Id>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                from: Option<u64>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                len: Option<u64>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                encoding: Option<String>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                if_none_match: Option<String>,
            }
            let w = Wire::deserialize(from)?;
            Ok(Self {
                file: w.file,
                share: w.share,
                from: w.from,
                len: w.len,
                encoding: w.encoding,
                if_none_match: w.if_none_match,
            })
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickAsked {
    pub basis: ReviewBasis,
    pub thread: Id,
    pub expected: Option<Id>,
    pub decision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickSeen {
    pub pick: ReviewPick,
    pub needs_reconfirmation: bool,
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewDefaults {
    pub follow_latest_private: bool,
    pub follow_latest_circle: bool,
    pub external_follow_live: bool,
    pub settle_mode: SettleMode,
    pub allow_typo_reconfirm: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewView {
    pub basis: ReviewBasis,
    pub defaults: ReviewDefaults,
    pub carry: CarryReport,
    pub picks: Vec<PickSeen>,
    pub batches: Vec<ReviewBatch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settle {
    pub basis: ReviewBasis,
    /// The exact pending delta the reviewer saw.
    pub picks: Vec<Id>,
    pub recipients: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deliver {
    pub file: Id,
    pub batch: Id,
    pub recipients: Vec<Id>,
}

/// Walks every form the declaration names, once each, with the Rust type
/// its bytes are (the FormWalker seam, `core_pack_api::forms`): an input
/// is the `args` inside the core's frame, an output the answer's bytes.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<Revise>(names::REVISE);
    w.form::<Revised>(names::REVISED);
    w.form::<RevisionManifest>(names::MANIFEST);
    w.form::<Share>(names::SHARE);
    w.form::<Shared>(names::SHARED);
    w.form::<PageRead>(names::PAGE_READ);
    w.form::<ReviewView>(names::REVIEW_VIEW);
    w.form::<PickAsked>(names::PICK_ASKED);
    w.form::<ReviewPick>(names::REVIEW_PICK);
    w.form::<Settle>(names::SETTLE);
    w.form::<ReviewBatch>(names::REVIEW_BATCH);
    w.form::<Deliver>(names::DELIVER);
    w.form::<Vec<ReviewBatchDelivery>>(names::DELIVERIES);
    w.form::<ArtifactAsked>(names::ARTIFACT_ASKED);
    w.form::<VersionAsked>(names::VERSION_ASKED);
    w.form::<Vec<VersionSeen>>(names::VERSIONS);
    w.form::<Vec<Unit>>(names::UNITS);
    w.form::<CarryAsked>(names::CARRY_ASKED);
    w.form::<Carried>(names::CARRIED);
    w.form::<FileMade>(names::FILE_MADE);
    w.form::<Pinned>(names::PINNED);
    w.form::<ListAsked>(names::LIST_ASKED);
    w.form::<Vec<FileSeen>>(names::FILES);
    w.form::<ReadAsked>(names::READ_ASKED);
    w.form::<BytesRead>(names::BYTES_READ);
    w.form::<DataSetArgs>(names::DATA_SET_ARGS);
    w.form::<DataSlotSeen>(names::DATA_SLOT_SEEN);
    w.form::<DataGetArgs>(names::DATA_GET_ARGS);
    w.form::<Option<DataSlotSeen>>(names::DATA_SLOT_FOUND);
    w.form::<DataListArgs>(names::DATA_LIST_ARGS);
    w.form::<DataSlotList>(names::DATA_SLOT_LIST);
    w.form::<BroadcastArgs>(names::BROADCAST_ARGS);
    w.form::<BroadcastAck>(names::BROADCAST_ACK);
    w.form::<PresenceArgs>(names::PRESENCE_ARGS);
    w.form::<PresenceRead>(names::PRESENCE_READ);
    w.form::<Vec<ThreadSeen>>(names::THREADS);
    w.form::<Upload>(names::UPLOAD);
    w.form::<Uploaded>(names::UPLOADED);
    w.form::<UploadChunk>(names::UPLOAD_CHUNK);
    w.form::<UploadChunked>(names::UPLOAD_CHUNKED);
    w.form::<FileVersion>(names::FILE_VERSION);
    w.form::<CommentAsked>(names::COMMENT_ASKED);
    w.form::<Commented>(names::COMMENTED);
    w.form::<ThreadNamed>(names::THREAD_NAMED);
    w.form::<ThreadState>(names::THREAD_STATE);
    w.form::<Assign>(names::ASSIGN);
    w.form::<Assigned>(names::ASSIGNED);
    w.form::<CarryThread>(names::CARRY_THREAD);
    w.form::<ThreadCarried>(names::THREAD_CARRIED);
    w.form::<String>(names::BRIEFING);
    w.form::<Publish>(names::PUBLISH);
    w.form::<Repoint>(names::REPOINT);
    w.form::<PointerNamed>(names::POINTER_NAMED);
    w.form::<Pointed>(names::POINTED);
    w.form::<Serve>(names::SERVE);
    w.form::<EntryAsked>(names::ENTRY_ASKED);
    w.form::<EntryMade>(names::ENTRY_MADE);
    w.form::<TreeReadAsked>(names::TREE_READ_ASKED);
    w.form::<EntryRead>(names::ENTRY_READ);
    w.form::<Admission>(names::ADMISSION);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its
    /// declaration names: every form the declaration names is walked,
    /// none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let against = walked.against(&crate::declaration());
        assert!(against.is_ok(), "{against:?}");
    }
}
