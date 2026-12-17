//! The pack's forms: the arguments inside the core's frame (`ActInput::args`), each verb's output, the requests and
//! answers of the port `artifacts.kind`, and the bodies of its rows. All are postcard, fields in the order written
//! here. A filler spells the port's forms again in its own crate (a pack's crate names no other pack's crate).
//!
//! An ARTIFACT is named by the key of its row ([`RowKey`]): a file of this pack is
//! `RowKey::by_id(TABLE_ENTITY, file)`, another kind's artifact is that kind's own row. A LOCATOR is bytes in the
//! kind's own form; this pack never reads one, it hands it to the kind's filler. A plain text file's locator is the
//! postcard form of [`TextSpan`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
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
    pub const THREADS: Name = Name::new("artifacts.form.threads");
    pub const UPLOAD: Name = Name::new("artifacts.form.upload");
    pub const UPLOADED: Name = Name::new("artifacts.form.uploaded");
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
    Detached { text: Option<String>, offers: Vec<Vec<u8>> },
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

/// The locator of a plain text file, as this pack's own filler reads and answers it: a half-open span in
/// characters of the decoded text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpan {
    pub start: u64,
    pub end: u64,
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
}

/// What `artifacts.read` and `artifacts.serve` answer: the stretch, and what names the whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BytesRead {
    pub version: u64,
    /// The hash and the length of the WHOLE of the version's bytes.
    pub hash: BlobHash,
    pub total: u64,
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// `artifacts.upload`: a new file (`file` none) or a new version of one. Bytes equal to the head's are no new
/// version: the head answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub file: Option<Id>,
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
    /// The version this one was made against when that is not the head (a fork); none: the head.
    pub fork_from: Option<u64>,
    /// What it was made from, for a copy of another artifact's version (a sealed file, a render).
    pub made_from: Option<VersionAsked>,
}

/// What `artifacts.upload` and `artifacts.export` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uploaded {
    pub file: Id,
    pub version: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    /// False when the bytes were the head's own and no version was written.
    pub new_version: bool,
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

/// A pointer's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Pointer {
    Published,
    Preview,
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

/// `artifacts.unpublish`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerNamed {
    pub artifact: RowKey,
    pub pointer: Pointer,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Serve {
    pub artifact: RowKey,
    pub pointer: Pointer,
    pub link: Option<String>,
    pub path: String,
    pub from: u64,
    pub len: Option<u64>,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeReadAsked {
    pub artifact: RowKey,
    pub at: TreeAt,
    pub path: String,
    pub from: u64,
    pub len: Option<u64>,
}

/// What `artifacts.tree.read` answers: the version the tree is of, the entry's path, the hash and the length of the
/// WHOLE entry, and the stretch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryRead {
    pub version: u64,
    pub path: String,
    pub hash: BlobHash,
    pub total: u64,
    pub bytes: Vec<u8>,
}

/// What `artifacts.admits` answers for a pointer (`PointerNamed`): whether its tier lets the proved actor of the
/// call through now. A pointer that is not there is `false`, as a pointer that lets this actor through not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Admission {
    pub admitted: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------------------------------------------

/// The body of an `artifacts.version` row, at `<file id>/v/<number, 8 bytes big-endian>`. The stamp says who and when.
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

/// The body of an `artifacts.numbering` row, at `<file id>/n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberingRow {
    /// The greatest number ever given to a version of the file.
    pub high_water: u64,
}

/// Walks every form the declaration names, once each, with the Rust type
/// its bytes are (the FormWalker seam, `core_pack_api::forms`): an input
/// is the `args` inside the core's frame, an output the answer's bytes.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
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
    w.form::<Vec<ThreadSeen>>(names::THREADS);
    w.form::<Upload>(names::UPLOAD);
    w.form::<Uploaded>(names::UPLOADED);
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
