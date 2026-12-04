//! A materialized folder (need G38): plain files laid on this machine's disk for one row, one
//! machine and one try, from bytes the Store already keeps, and collected back as staged digests.
//!
//! What the Store does here and nothing more: it lays the files of a manifest ([`FolderEntry`]),
//! each COPIED from a blob some row of the manifest uses (never a link to a file the Store keeps);
//! it collects what the holder changed as staged blobs ([`FolderDelta`]), moving no pointer; and it
//! ends a lease ([`FolderEnd`]) with its cleanup owed on disk first, so a crash in the middle is
//! finished at the next open. An erase of a source row or of the lease's row reaches every folder.
//!
//! What it can NOT reach: the place on disk is handed only to the holder of the [`crate::WriteHandle`]
//! (the Gate), never to a body; the opaque handle a pack sees and the host's mount are the Gate's
//! (join J5). Nothing here reads a Setting or judges who may see a row: the Gate does, before.

use crate::{BlobHash, RowKey};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};

/// The refusals of a materialized folder.
pub mod folder_words {
    use core_base::register::Name;
    /// A relative path is empty, absolute, or names `.`, `..`, an empty part, a backslash or a NUL.
    pub const PATH_ESCAPES: Name = Name::new("store.folder_path_escapes");
    /// The lease named is not the one the folder was laid for (another row, machine or try), or
    /// the folder is to be laid for a machine that is not this one.
    pub const NOT_YOUR_LEASE: Name = Name::new("store.folder_not_your_lease");
    /// No live folder holds this lease (never laid, or ended).
    pub const NO_FOLDER: Name = Name::new("store.folder_none");
    /// A folder is already laid for this lease.
    pub const ALREADY_LAID: Name = Name::new("store.folder_already_laid");
    /// An entry's bytes are not a blob its row uses now: not an admitted source.
    pub const NOT_ADMITTED: Name = Name::new("store.folder_source_not_admitted");
    /// The store keeps no files (the engine in memory opened with none): it lays no folder.
    pub const NO_DISK: Name = Name::new("store.folder_needs_disk");
}

/// The purpose of the id of a lease ([`FolderLease::id`]).
pub const PURPOSE_FOLDER_LEASE: Purpose = Purpose::new("store.folder_lease");

/// Who a folder is lent to: the row that owns it (a workspace's area), on which machine, for which
/// try. Every call on a folder names the whole lease; a lease of another row, machine or try is
/// refused with [`folder_words::NOT_YOUR_LEASE`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderLease {
    pub row: RowKey,
    pub machine: Id,
    pub attempt: Id,
}

impl FolderLease {
    /// The id of the lease: one folder per row, machine and try.
    pub fn id(&self) -> Id {
        Id::of(
            PURPOSE_FOLDER_LEASE,
            &[self.row.table.as_str().as_bytes(), &self.row.key, &self.machine.to_stored(), &self.attempt.to_stored()],
        )
    }
}

/// One file of a folder: its path inside the folder (parts joined by `/`), the row whose bytes it
/// holds, and the BLAKE3 hash of those bytes ([`BlobHash`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FolderEntry {
    pub relative_path: String,
    pub row: RowKey,
    pub hash: BlobHash,
}

/// What the holder changed since the folder was laid, in path order. `staged`: each file changed
/// or added, its bytes staged as a blob ([`crate::WriteHandle::stage_blob`]) under `hash`, with
/// `row` the source row it was laid from (the lease's row for a new file); a commit of the Gate's
/// binds them, nothing here moves a pointer. `removed`: the laid entries whose file is gone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderDelta {
    pub staged: Vec<FolderEntry>,
    pub removed: Vec<FolderEntry>,
}

/// How a lease ends ([`crate::WriteHandle::end_folder`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderEnd {
    /// Stage every change first; when that cannot be done the lease does not end.
    Salvage,
    /// The caller asked to drop the changes: they are named in [`FolderEnded::lost`].
    Drop,
}

/// The report of an ended lease, given only once the folder's bytes are gone from the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderEnded {
    /// The changes staged before the bytes went ([`FolderEnd::Salvage`]).
    pub salvaged: FolderDelta,
    /// The paths changed, added or removed by the holder whose change was dropped ([`FolderEnd::Drop`]).
    pub lost: Vec<String>,
}

// SKELETON[c-folder-1]: the signatures first; the bodies refuse until the next commit of this run.
impl crate::WriteHandle {
    /// Lays the folder of `lease` on this machine (`here`, the host's machine id handed down by the
    /// Gate): every entry's bytes COPIED from the blob `hash` that the row `row` uses now. Refused
    /// when `lease.machine` is not `here`, a path escapes the folder, a source is not admitted, or
    /// a folder is already laid for the lease. It can NOT reach a byte that no row of the manifest
    /// uses, nor a place outside the store's folder.
    pub fn materialize_folder(&mut self, here: &Id, lease: &FolderLease, entries: &[FolderEntry]) -> Result<(), Refusal> {
        let _ = (here, lease, entries);
        Err(Refusal::new(folder_words::NO_FOLDER, "not built yet"))
    }

    /// Stages what the holder changed in the folder of `lease` and answers the delta. Moves no
    /// pointer and commits nothing. It can NOT read a link or a file outside the folder.
    pub fn collect_folder(&mut self, lease: &FolderLease) -> Result<FolderDelta, Refusal> {
        let _ = lease;
        Err(Refusal::new(folder_words::NO_FOLDER, "not built yet"))
    }

    /// Ends the lease at once (no call on it is served after the cleanup is owed on disk), then
    /// removes its bytes; the report comes only once they are gone. A crash in between is finished
    /// at the next open.
    pub fn revoke_folder(&mut self, lease: &FolderLease, how: FolderEnd) -> Result<FolderEnded, Refusal> {
        let _ = (lease, how);
        Err(Refusal::new(folder_words::NO_FOLDER, "not built yet"))
    }

    /// The place on disk of the live folder of `lease`, for the host's mount through the Gate. Never
    /// handed to a body.
    pub fn folder_place(&self, lease: &FolderLease) -> Result<std::path::PathBuf, Refusal> {
        let _ = lease;
        Err(Refusal::new(folder_words::NO_FOLDER, "not built yet"))
    }

    /// Every live lease with its manifest, in id order: what a salvage job looks through.
    pub fn folder_leases(&self) -> Vec<(FolderLease, Vec<FolderEntry>)> {
        Vec::new()
    }

    /// Every file of a live folder that holds bytes of the row `row` (laid from it, or with the hash
    /// of a blob it uses): empty once an erase of the row reached every folder.
    pub fn folder_copies_of(&self, row: &RowKey) -> Vec<(FolderLease, String)> {
        let _ = row;
        Vec::new()
    }
}
