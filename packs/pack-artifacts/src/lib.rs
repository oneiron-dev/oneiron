//! The **artifacts** pack: what every deliverable offers whatever its kind. A numbered history of versions, a
//! thread of review on an address inside a version, an export as a file, and a published pointer that names one
//! immutable version. It writes no kind's body: a kind's own pack fills the port [`port::KIND`], and this pack
//! fills it for plain files ([`kinds::FILE`]).
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. EVERY name the pack declares is in this file.
//!
//! // CHOICE[ART-2]: there is no wrapper row. An artifact is the row of its own kind (a file of this pack, a deck, a
//! // note, a repository), named in every form by its row key.
//! // CHOICE[ART-3]: publishing is a pointer here and serving is a host's: there is no pack "artifact hosting".

pub mod anchor_text;
pub mod block_pairing;
pub(crate) mod body;
mod declaration;
#[cfg(test)]
mod tests;
pub mod forms;
pub mod reattach_rules;
pub mod restored_anchor;
pub mod serve_check;
pub mod thread_text;
pub mod version_numbering;

pub use body::pointers::pointer_key;
pub use body::{ArtifactsBody, file_key, version_key};
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its Rust type
/// (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("artifacts");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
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

/// Its tables: each kind above but the file (an Entity of Memory's) lives in a table of the pack's own.
pub mod tables {
    use core_pack_api::base::register::Name;
    pub const VERSION: Name = Name::new("artifacts.version");
    pub const THREAD: Name = Name::new("artifacts.thread");
    pub const COMMENT: Name = Name::new("artifacts.comment");
    pub const POINTER: Name = Name::new("artifacts.pointer");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const LIST: Name = Name::new("artifacts.list");
    pub const VERSIONS: Name = Name::new("artifacts.versions");
    pub const READ: Name = Name::new("artifacts.read");
    /// The units of one version with their locators: the address of each part, as the kind's filler answers it.
    pub const UNITS: Name = Name::new("artifacts.units");
    pub const THREADS: Name = Name::new("artifacts.threads");
    pub const UPLOAD: Name = Name::new("artifacts.upload");
    pub const EXPORT: Name = Name::new("artifacts.export");
    pub const VERSION_ARCHIVE: Name = Name::new("artifacts.version.archive");
    pub const VERSION_RESTORE: Name = Name::new("artifacts.version.restore");
    pub const COMMENT: Name = Name::new("artifacts.comment");
    pub const COMMENT_REMOVE: Name = Name::new("artifacts.comment.remove");
    pub const COMMENT_RESTORE: Name = Name::new("artifacts.comment.restore");
    pub const THREAD_RESOLVE: Name = Name::new("artifacts.thread.resolve");
    pub const THREAD_REOPEN: Name = Name::new("artifacts.thread.reopen");
    pub const THREAD_ASSIGN: Name = Name::new("artifacts.thread.assign");
    pub const THREAD_CARRY: Name = Name::new("artifacts.thread.carry");
    /// The briefing of the task a thread was assigned to.
    pub const THREAD_BRIEF: Name = Name::new("artifacts.thread.brief");
    pub const PUBLISH: Name = Name::new("artifacts.publish");
    pub const REPOINT: Name = Name::new("artifacts.repoint");
    pub const UNPUBLISH: Name = Name::new("artifacts.unpublish");
    pub const SERVE: Name = Name::new("artifacts.serve");
    /// One entry of a pinned tree by its path, at a version or at a pointer: its hash, its length and a stretch.
    pub const TREE_READ: Name = Name::new("artifacts.tree.read");
    /// Whether a pointer's tier, as it is stored, lets the proved actor of the call through.
    pub const ADMITS: Name = Name::new("artifacts.admits");
}

/// The port a kind's own pack fills, and its six operations. None writes; each answers inside the vault.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const KIND: Name = Name::new("artifacts.kind");
    /// The versions of an artifact: request [`crate::forms::ArtifactAsked`], answer `Vec<`[`crate::forms::VersionSeen`]`>`.
    pub const VERSIONS: Name = Name::new("artifacts.kind.versions");
    /// The units of one version and their locators: request [`crate::forms::VersionAsked`], answer `Vec<`[`crate::forms::Unit`]`>`.
    pub const UNITS: Name = Name::new("artifacts.kind.units");
    /// Carry a locator from one version to another: request [`crate::forms::CarryAsked`], answer [`crate::forms::Carried`].
    pub const CARRY: Name = Name::new("artifacts.kind.carry");
    /// A file of one version: request [`crate::forms::VersionAsked`], answer [`crate::forms::FileMade`].
    pub const FILE: Name = Name::new("artifacts.kind.file");
    /// The bytes to pin for one version: request [`crate::forms::VersionAsked`], answer [`crate::forms::Pinned`].
    pub const PIN: Name = Name::new("artifacts.kind.pin");
    /// The bytes of one entry of a version's tree: request [`crate::forms::EntryAsked`], answer [`crate::forms::EntryMade`].
    /// Filled by a kind whose `pin` answers a tree; a plain file pins none.
    pub const ENTRY: Name = Name::new("artifacts.kind.entry");
}

/// This pack's own entries for the port, for plain files. Only the core calls them.
pub mod fills {
    use core_pack_api::base::register::Name;
    pub const VERSIONS: Name = Name::new("artifacts.file.versions");
    pub const UNITS: Name = Name::new("artifacts.file.units");
    pub const CARRY: Name = Name::new("artifacts.file.carry");
    pub const FILE: Name = Name::new("artifacts.file.file");
    pub const PIN: Name = Name::new("artifacts.file.pin");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Which pack fills [`super::port::KIND`] for a kind of row: a map from the kind's name to the pack's name. A
    /// kind with no entry answers `artifacts.no_filler`.
    pub const KIND_FILLERS: Name = Name::new("artifacts.kind.fillers");
    /// The tier a new pointer starts at when the publish names none.
    pub const PUBLISH_TIER: Name = Name::new("artifacts.publish.tier");
    /// On: a publish to the public tier asks a human for that one artifact. Risky.
    pub const PUBLIC_NEEDS_A_PERSON: Name = Name::new("artifacts.public.needs_a_person");
    /// How many places a detached comment is offered. Not set by default: every place.
    pub const CARRY_OFFERS: Name = Name::new("artifacts.carry.offers");
    /// The most bytes of a thread's briefing. Not set by default: the whole thread.
    pub const BRIEFING_MAX_BYTES: Name = Name::new("artifacts.briefing.max_bytes");
    /// The most bytes of an export's name. Not set by default: any length.
    pub const EXPORT_NAME_MAX_BYTES: Name = Name::new("artifacts.export.name_max_bytes");
    /// The most bytes of an export's media type. Not set by default: any length.
    pub const EXPORT_MEDIA_TYPE_MAX_BYTES: Name = Name::new("artifacts.export.media_type_max_bytes");
}

/// The one unguarded effect of its writes: rows of this pack change.
pub const EFFECT_ROWS: Name = Name::new("artifacts.rows");
/// The effect of a publish and a repoint: a pointer the audience can read stands or moves.
pub const EFFECT_PUBLISHED: Name = Name::new("artifacts.published");

/// The purposes of the ids this pack makes.
pub mod purposes {
    use super::Purpose;
    /// A thread's id, from the act that opened it.
    pub const THREAD: Purpose = Purpose::new("artifacts.thread_id");
    /// A comment's id, from the act that wrote it.
    pub const COMMENT: Purpose = Purpose::new("artifacts.comment_id");
    /// The file an export lands as, from the artifact it was made from.
    pub const EXPORT: Purpose = Purpose::new("artifacts.export_of");
    /// The digest kept of a link's token (the token itself is in no row).
    pub const LINK_TOKEN: Purpose = Purpose::new("artifacts.link_token");
}

/// The words a done act's receipt can end in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const UPLOADED: Name = Name::new("artifacts.uploaded");
    pub const EXPORTED: Name = Name::new("artifacts.exported");
    pub const COMMENTED: Name = Name::new("artifacts.commented");
    pub const RESOLVED: Name = Name::new("artifacts.resolved");
    pub const ASSIGNED: Name = Name::new("artifacts.assigned");
    pub const CARRIED: Name = Name::new("artifacts.carried");
    pub const DETACHED: Name = Name::new("artifacts.detached");
    pub const PUBLISHED: Name = Name::new("artifacts.pointer_published");
    pub const REPOINTED: Name = Name::new("artifacts.repointed");
    pub const UNPUBLISHED: Name = Name::new("artifacts.unpublished");

    pub const ALL: &[Name] = &[UPLOADED, EXPORTED, COMMENTED, RESOLVED, ASSIGNED, CARRIED, DETACHED, PUBLISHED, REPOINTED, UNPUBLISHED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The arguments do not read as the verb's form.
    pub const UNREADABLE: Name = Name::new("artifacts.unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("artifacts.no_such_entry");
    /// No artifact at that key that this act is shown at its place.
    pub const NO_SUCH_ARTIFACT: Name = Name::new("artifacts.no_such_artifact");
    /// The version named is 0, was never recorded, or is archived.
    pub const NO_SUCH_VERSION: Name = Name::new("artifacts.no_such_version");
    /// No thread or comment with that id on the artifact.
    pub const NO_SUCH_THREAD: Name = Name::new("artifacts.no_such_thread");
    /// No pack is named for the kind of the artifact's row (`artifacts.kind.fillers`).
    pub const NO_FILLER: Name = Name::new("artifacts.no_filler");
    /// The filler's answer does not read as the port's form.
    pub const FILLER_UNREADABLE: Name = Name::new("artifacts.filler_unreadable");
    /// The stored numbers of a file's versions do not agree, or the fork's parent is not a version.
    pub const VERSION_REFUSED: Name = Name::new("artifacts.version_refused");
    /// A name, a media type, a path or a comment's text breaks its rule.
    pub const FORM_REFUSED: Name = Name::new("artifacts.form_refused");
    /// The pointer is not there, or does not stand as the call expected it.
    pub const NOT_PUBLISHED: Name = Name::new("artifacts.not_published");
    /// The pointer moved since the caller read it: the expected version is not the one it names.
    pub const POINTER_MOVED: Name = Name::new("artifacts.pointer_moved");
    /// The pinned bytes are not on this machine yet.
    pub const BYTES_NOT_HERE: Name = Name::new("artifacts.bytes_not_here");
    /// The tier asked for needs an audience the core does not give yet (a link's holder, anyone).
    pub const TIER_NOT_BUILT: Name = Name::new("artifacts.tier_not_built");
    /// A thread that is not detached was handed a place to pick, or the place picked was not offered.
    pub const CARRY_REFUSED: Name = Name::new("artifacts.carry_refused");
    /// A count or a size the caller chose passed a ceiling in code; the refusal names the ceiling.
    pub const OVER_CEILING: Name = Name::new("artifacts.over_ceiling");
    /// No entry at that path of a tree this caller may read: the path is not in the tree, the tree or its pointer
    /// is not there or not let through to this caller, or the artifact is not there. One answer for all.
    pub const NO_TREE_ENTRY: Name = Name::new("artifacts.no_tree_entry");

    pub const ALL: &[Name] = &[UNREADABLE, NO_SUCH_ENTRY, NO_SUCH_ARTIFACT, NO_SUCH_VERSION, NO_SUCH_THREAD, NO_FILLER, FILLER_UNREADABLE, VERSION_REFUSED, FORM_REFUSED, NOT_PUBLISHED, POINTER_MOVED, BYTES_NOT_HERE, TIER_NOT_BUILT, CARRY_REFUSED, OVER_CEILING, NO_TREE_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ArtifactsBody {
    ArtifactsBody::new()
}
