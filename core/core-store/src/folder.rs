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

use crate::files::{StoreFiles, io, write_whole};
use crate::engine::hold;
use crate::{BlobHash, RowKey, WriteHandle};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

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
    /// The lease's row does not stand, or an entry's bytes are not a blob its row uses now: not an
    /// admitted source.
    pub const NOT_ADMITTED: Name = Name::new("store.folder_source_not_admitted");
    /// Two entries name one path, or one entry's path is a folder of another's.
    pub const PATHS_CLASH: Name = Name::new("store.folder_paths_clash");
    /// The store keeps no files (the engine in memory opened with none): it lays no folder.
    pub const NO_DISK: Name = Name::new("store.folder_needs_disk");
    /// A file is over [`crate::FOLDER_FILE_MOST`] bytes at the moment of the act: a holder's file is
    /// not read, so not staged (remove or shorten it, then save again); a source is not laid.
    pub const FILE_TOO_LARGE: Name = Name::new("store.folder_file_too_large");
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

/// How a lease ends ([`crate::WriteHandle::revoke_folder`]).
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
    /// Set when the folder could not be read in full ([`FolderEnd::Drop`] only): its changes were
    /// dropped, the ones not in `lost` unnamed, for this reason.
    pub not_read: Option<String>,
    /// Set when the lease ended but its bytes could not be removed yet (the host still holds the
    /// folder, say), for this reason: the cleanup is owed on disk and
    /// [`crate::WriteHandle::finish_owed_folders`] (a tick, the next open) finishes it. What was
    /// salvaged is staged all the same.
    pub cleanup_owed: Option<String>,
}


/// The folder beside the store's files that holds every materialized folder: `<id>/` is one
/// folder's files, `<id>.lease` its manifest, `<id>.owed` the mark of a cleanup owed.
const FOLDERS: &str = "folders";

/// What the folders of a write handle track beside their manifests.
#[derive(Debug, Default)]
pub(crate) struct FolderBytes {
    /// Erased bytes an erase's reach has not yet removed from every folder: looked for again by
    /// the next reach and by [`WriteHandle::folder_copies_of`].
    pub(crate) erased_owed: BTreeSet<BlobHash>,
    /// Bytes a folder's save staged and no commit has bound yet: the stagings an erase takes back.
    pub(crate) stagings: BTreeSet<BlobHash>,
}

/// The manifest of one live folder, as kept on disk beside it (`<id>.lease`) and in the handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Laid {
    lease: FolderLease,
    entries: Vec<FolderEntry>,
}

fn dir_of(hex: &str) -> String {
    format!("{FOLDERS}/{hex}")
}

/// Refuses a path that is empty, absolute, or names `.`, `..`, an empty part, a backslash or a NUL.
fn check_path(path: &str) -> Result<(), Refusal> {
    let escapes = path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || path.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if escapes {
        return Err(Refusal::new(folder_words::PATH_ESCAPES, format!("the path {path:?} leaves the folder or names no file in it")));
    }
    Ok(())
}

/// Every path checked, none twice, none a folder of another.
fn check_paths(entries: &[FolderEntry]) -> Result<(), Refusal> {
    let mut paths = BTreeSet::new();
    for entry in entries {
        check_path(&entry.relative_path)?;
        if !paths.insert(entry.relative_path.as_str()) {
            return Err(Refusal::new(folder_words::PATHS_CLASH, format!("two entries name the path {:?}", entry.relative_path)));
        }
    }
    for path in &paths {
        let mut prefix = String::new();
        for part in path.split('/') {
            if !prefix.is_empty() && paths.contains(prefix.as_str()) {
                return Err(Refusal::new(folder_words::PATHS_CLASH, format!("the path {prefix:?} is a file and a folder of {path:?}")));
            }
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
        }
    }
    Ok(())
}

/// Every plain file under `root`, by its path inside it, in path order, walked from held handles
/// ([`StoreFiles::walk_beneath`]): a link is neither listed nor entered.
fn walk(files: &dyn StoreFiles, root: &str) -> Result<Vec<String>, Refusal> {
    files.walk_beneath(root).map_err(|e| io("list a folder's files", e))
}

/// Removes the files, the manifest and the mark of the folder `hex`, each durably; the mark goes
/// last, so a crash at any step leaves the cleanup owed for the next open.
fn finish_cleanup(files: &dyn StoreFiles, hex: &str) -> Result<(), Refusal> {
    files.remove_tree(&dir_of(hex)).map_err(|e| io("remove a folder's bytes", e))?;
    files.remove(&format!("{FOLDERS}/{hex}.lease")).map_err(|e| io("remove a folder's manifest", e))?;
    files.flush_folder(FOLDERS).map_err(|e| io("flush the folder of folders", e))?;
    files.remove(&format!("{FOLDERS}/{hex}.owed")).map_err(|e| io("remove a folder's owed cleanup", e))?;
    files.flush_folder(FOLDERS).map_err(|e| io("flush the folder of folders", e))
}

impl WriteHandle {
    /// The store's files when they keep a folder on disk.
    fn folder_files(&self) -> Result<Arc<dyn StoreFiles>, Refusal> {
        match self.files() {
            Some(files) if files.folder().is_some() => Ok(files.clone()),
            _ => Err(Refusal::new(folder_words::NO_DISK, "this store keeps no files on a disk; it lays no folder")),
        }
    }

    /// The live folder of exactly `lease`; a live folder of its row under another lease refuses.
    fn live_folder(&self, lease: &FolderLease) -> Result<(Arc<dyn StoreFiles>, Id, Laid), Refusal> {
        let files = self.folder_files()?;
        let id = lease.id();
        match self.folders.get(&id) {
            Some(laid) if laid.lease == *lease => Ok((files, id, laid.clone())),
            _ if self.folders.values().any(|l| l.lease.row == lease.row) => {
                Err(Refusal::new(folder_words::NOT_YOUR_LEASE, "the folder of this row is lent to another machine or try"))
            }
            _ => Err(Refusal::new(folder_words::NO_FOLDER, "no live folder holds this lease")),
        }
    }

    /// Lays the folder of `lease` on this machine (`here`, the host's machine id handed down by the
    /// Gate): every entry's bytes COPIED from the blob `hash` that the row `row` uses now, so a
    /// change in the folder never reaches a file the Store keeps. Refused when `lease.machine` is
    /// not `here` or a live folder of the row is lent under another lease
    /// ([`folder_words::NOT_YOUR_LEASE`]), a path escapes the folder or two clash, a source is not
    /// admitted, or the lease's folder is laid already. The cleanup is owed on disk before the
    /// first byte, so a crash while laying leaves nothing at the next open. It can NOT reach a
    /// byte that no row of the manifest uses, nor a place outside the store's folder.
    pub fn materialize_folder(&mut self, here: &Id, lease: &FolderLease, entries: &[FolderEntry]) -> Result<(), Refusal> {
        self.inner_alive()?;
        let files = self.folder_files()?;
        if lease.machine != *here {
            return Err(Refusal::new(folder_words::NOT_YOUR_LEASE, "the lease names another machine; a folder is laid only on its own"));
        }
        let id = lease.id();
        if self.folders.contains_key(&id) {
            return Err(Refusal::new(folder_words::ALREADY_LAID, "a folder is laid for this lease already"));
        }
        if self.folders.values().any(|l| l.lease.row == lease.row) {
            return Err(Refusal::new(folder_words::NOT_YOUR_LEASE, "the folder of this row is lent to another machine or try"));
        }
        check_paths(entries)?;
        {
            let state = hold(self.state());
            if !state.rows.contains_key(&lease.row) {
                return Err(Refusal::new(folder_words::NOT_ADMITTED, "the lease's row does not stand; a folder is laid for a row the store keeps"));
            }
            if let Some(e) = entries.iter().find(|e| !state.rows.contains_key(&e.row) || !state.blob_rows.get(&e.row).is_some_and(|b| b.contains(&e.hash))) {
                return Err(Refusal::new(folder_words::NOT_ADMITTED, format!("the bytes of {:?} are not a blob its row uses now", e.relative_path)));
            }
        }
        let hex = id.to_hex();
        let dir = dir_of(&hex);
        files.make_folder(FOLDERS).map_err(|e| io("make the folder of folders", e))?;
        // A cleanup of this lease's folder still owed goes first: nothing old is laid over.
        if files.exists(&format!("{FOLDERS}/{hex}.owed")).map_err(|e| io("look for an owed cleanup", e))? {
            finish_cleanup(files.as_ref(), &hex)?;
        }
        write_whole(files.as_ref(), FOLDERS, &format!("{hex}.owed"), &[])?;
        let laid = Laid { lease: lease.clone(), entries: entries.to_vec() };
        let lay = || -> Result<(), Refusal> {
            files.make_folder(&dir).map_err(|e| io("make a folder", e))?;
            for entry in entries {
                if let Some((parent, _)) = entry.relative_path.rsplit_once('/') {
                    files.make_folder(&format!("{dir}/{parent}")).map_err(|e| io("make a folder", e))?;
                }
                let bytes = self.inner_blob(&entry.hash)?.ok_or_else(|| {
                    Refusal::new(folder_words::NOT_ADMITTED, format!("the bytes of {:?} are not kept on this machine", entry.relative_path))
                })?;
                if bytes.len() as u64 > crate::FOLDER_FILE_MOST {
                    return Err(Refusal::new(folder_words::FILE_TOO_LARGE, format!("the file {:?} is over {} bytes; it is not laid", entry.relative_path, crate::FOLDER_FILE_MOST)));
                }
                files.write_new(&format!("{dir}/{}", entry.relative_path), &bytes).map_err(|e| io("lay a folder's file", e))?;
            }
            let manifest = core_rows::form::encode(&laid).map_err(|e| Refusal::new(crate::words::IO, format!("the manifest has no stored form: {e}")))?;
            write_whole(files.as_ref(), FOLDERS, &format!("{hex}.lease"), &manifest)?;
            files.remove(&format!("{FOLDERS}/{hex}.owed")).map_err(|e| io("remove a folder's owed cleanup", e))?;
            files.flush_folder(FOLDERS).map_err(|e| io("flush the folder of folders", e))
        };
        if let Err(refused) = lay() {
            // What is laid goes now, or at the next open: the mark of the owed cleanup is still there.
            let _ = finish_cleanup(files.as_ref(), &hex);
            return Err(refused);
        }
        self.folders.insert(id, laid);
        Ok(())
    }

    /// Stages what the holder changed in the folder of `lease` and answers the delta. Moves no
    /// pointer and commits nothing: the Gate's commit binds the staged digests (`stage_blob`'s
    /// hold). It can NOT read a link or a file outside the folder.
    pub fn collect_folder(&mut self, lease: &FolderLease) -> Result<FolderDelta, Refusal> {
        self.inner_alive()?;
        let (files, id, laid) = self.live_folder(lease)?;
        Ok(self.changes(files.as_ref(), &id, &laid, true)?.0)
    }

    /// The changes of a live folder against its manifest, staged when `stage`; with the paths they touch.
    fn changes(&mut self, files: &dyn StoreFiles, id: &Id, laid: &Laid, stage: bool) -> Result<(FolderDelta, Vec<String>), Refusal> {
        let dir = dir_of(&id.to_hex());
        let laid_at: BTreeMap<&str, &FolderEntry> = laid.entries.iter().map(|e| (e.relative_path.as_str(), e)).collect();
        let mut delta = FolderDelta::default();
        let mut touched = Vec::new();
        let mut seen = BTreeSet::new();
        for path in walk(files, &dir)? {
            let read = files.read_beneath(&dir, &path).map_err(|e| match e.kind() {
                std::io::ErrorKind::FileTooLarge => {
                    Refusal::new(folder_words::FILE_TOO_LARGE, format!("the file {path:?} is over {} bytes; it is not read", crate::FOLDER_FILE_MOST))
                }
                _ => io("read a folder's file", e),
            });
            let Some(bytes) = read? else { continue };
            seen.insert(path.clone());
            let hash = BlobHash::of(&bytes);
            let source = laid_at.get(path.as_str());
            if source.is_some_and(|e| e.hash == hash) {
                continue;
            }
            if stage {
                self.stage_blob(&bytes)?;
                self.folder_bytes.stagings.insert(hash);
            }
            let row = source.map_or_else(|| laid.lease.row.clone(), |e| e.row.clone());
            delta.staged.push(FolderEntry { relative_path: path.clone(), row, hash });
            touched.push(path);
        }
        for entry in laid.entries.iter().filter(|e| !seen.contains(&e.relative_path)) {
            delta.removed.push(entry.clone());
            touched.push(entry.relative_path.clone());
        }
        touched.sort();
        Ok((delta, touched))
    }

    /// Ends the lease: with [`FolderEnd::Salvage`] every change is staged first (when that cannot
    /// be done, nothing ends); with [`FolderEnd::Drop`] the changes are named in the report. Then
    /// the cleanup is owed on disk and the lease ends at once (no call on it is served), and its
    /// bytes are removed. Once the lease ended the report is given: when the bytes could not go
    /// yet it says so ([`FolderEnded::cleanup_owed`]), and the next open or
    /// [`WriteHandle::finish_owed_folders`] removes them; a crash after the cleanup was owed too.
    pub fn revoke_folder(&mut self, lease: &FolderLease, how: FolderEnd) -> Result<FolderEnded, Refusal> {
        self.inner_alive()?;
        let (files, id, laid) = self.live_folder(lease)?;
        let ended = match how {
            FolderEnd::Salvage => FolderEnded { salvaged: self.changes(files.as_ref(), &id, &laid, true)?.0, ..FolderEnded::default() },
            // A drop always ends: what cannot be read is said, not a reason to keep the lease.
            FolderEnd::Drop => match self.changes(files.as_ref(), &id, &laid, false) {
                Ok((_, lost)) => FolderEnded { lost, ..FolderEnded::default() },
                Err(refused) => FolderEnded { not_read: Some(refused.why.to_string()), ..FolderEnded::default() },
            },
        };
        let cleanup_owed = self.end_lease(files.as_ref(), &id)?;
        Ok(FolderEnded { cleanup_owed, ..ended })
    }

    /// Owes the cleanup on disk, ends the lease in the handle, and removes the bytes. Refused only
    /// when the cleanup could not be owed (the lease then stands); once the lease ended, a cleanup
    /// that failed is answered as the reason it stays owed.
    fn end_lease(&mut self, files: &dyn StoreFiles, id: &Id) -> Result<Option<String>, Refusal> {
        let hex = id.to_hex();
        write_whole(files, FOLDERS, &format!("{hex}.owed"), &[])?;
        self.folders.remove(id);
        Ok(finish_cleanup(files, &hex).err().map(|refused| refused.why.to_string()))
    }

    /// Finishes what the folders still owe: every cleanup owed on disk (a revoke, or a lay cut half
    /// way) and the reach of every row the moment no longer has (an erase whose removal was cut).
    /// Each is tried, and the first refusal is given after the others ran. The open of a store calls
    /// it and opens even when it refuses (a holder must not keep the vault shut); the Gate calls it
    /// again at a tick until [`WriteHandle::folder_copies_of`] of an erased row is empty.
    pub fn finish_owed_folders(&mut self) -> Result<(), Refusal> {
        self.inner_alive()?;
        let Ok(files) = self.folder_files() else { return Ok(()) };
        if !files.exists(FOLDERS).map_err(|e| io("look for the folder of folders", e))? {
            return Ok(());
        }
        let mut first = None;
        for name in files.list(FOLDERS).map_err(|e| io("list the folder of folders", e))? {
            let done = if let Some(hex) = name.strip_suffix(".owed") {
                finish_cleanup(files.as_ref(), hex)
            } else if name.ends_with(".tmp") {
                files.remove(&format!("{FOLDERS}/{name}")).map_err(|e| io("remove a half-written manifest", e))
            } else {
                Ok(())
            };
            if let Err(refused) = done {
                first.get_or_insert(refused);
            }
        }
        let rows = hold(self.state()).rows.clone();
        if let Err(refused) = self.reach_folders(&|row| !rows.contains_key(row), &BTreeSet::new()) {
            first.get_or_insert(refused);
        }
        first.map_or(Ok(()), Err)
    }

    /// At open, for the writer: takes the live folders from their manifests (a folder whose cleanup
    /// is owed is not live), owes the cleanup of a folder whose manifest cannot be read or that no
    /// manifest names, then finishes what is owed ([`WriteHandle::finish_owed_folders`]). Only a
    /// manifest that cannot be read off the disk refuses the open.
    pub(crate) fn open_folders(&mut self) -> Result<(), Refusal> {
        let Ok(files) = self.folder_files() else { return Ok(()) };
        if !files.exists(FOLDERS).map_err(|e| io("look for the folder of folders", e))? {
            return Ok(());
        }
        let names = files.list(FOLDERS).map_err(|e| io("list the folder of folders", e))?;
        let owed: BTreeSet<&str> = names.iter().filter_map(|n| n.strip_suffix(".owed")).collect();
        let mut unkept = Vec::new();
        for name in &names {
            let Some(hex) = name.strip_suffix(".lease").filter(|hex| !owed.contains(hex)) else { continue };
            let stored = files.read(&format!("{FOLDERS}/{name}")).map_err(|e| io("read a folder's manifest", e))?.unwrap_or_default();
            match core_rows::form::decode::<Laid>(&stored) {
                Ok(laid) if laid.lease.id().to_hex() == hex => {
                    self.folders.insert(laid.lease.id(), laid);
                }
                // A manifest that cannot be read names no bytes to keep: the folder goes.
                _ => unkept.push(hex.to_string()),
            }
        }
        let live: BTreeSet<String> = self.folders.keys().map(Id::to_hex).collect();
        for dir in files.list_folders(FOLDERS).map_err(|e| io("list the folder of folders", e))? {
            if !live.contains(&dir) && !owed.contains(dir.as_str()) && !unkept.contains(&dir) {
                unkept.push(dir);
            }
        }
        for hex in unkept {
            // A mark not written now is written at the next open: the folder is served to nobody.
            let _ = write_whole(files.as_ref(), FOLDERS, &format!("{hex}.owed"), &[]);
        }
        let _ = self.finish_owed_folders();
        Ok(())
    }

    /// An erase reaches every folder: a live folder whose own row is `gone` ends with its bytes; in
    /// EVERY other live folder a file laid from a `gone` row, and any file holding erased bytes
    /// (`freed` by the commit, or laid from a `gone` row, when no row of the store uses them now),
    /// is removed; a staged copy of erased bytes is taken back. Each folder is tried; the manifests
    /// drop their erased entries only once every folder was reached, so until then they name the
    /// erased bytes for the next reach and for [`WriteHandle::folder_copies_of`]. Called after
    /// every commit that deletes a row and at open.
    pub(crate) fn reach_folders(&mut self, gone: &dyn Fn(&RowKey) -> bool, freed: &BTreeSet<BlobHash>) -> Result<(), Refusal> {
        let erased: BTreeSet<BlobHash> = {
            let state = hold(self.state());
            let laid_gone = self.folders.values().flat_map(|l| l.entries.iter()).filter(|e| gone(&e.row)).map(|e| e.hash);
            freed.iter().copied().chain(laid_gone).chain(self.folder_bytes.erased_owed.iter().copied()).filter(|h| !state.blob_uses.contains_key(h)).collect()
        };
        self.drop_erased_stagings(&erased)?;
        if self.folders.is_empty() {
            self.folder_bytes.erased_owed.clear();
            return Ok(());
        }
        let files = self.folder_files()?;
        let leases: Vec<(Id, Laid)> = self.folders.iter().map(|(id, laid)| (*id, laid.clone())).collect();
        let mut first = None;
        let mut emptied = Vec::new();
        for (id, laid) in leases {
            if gone(&laid.lease.row) {
                // The holder's changes go with its row; they are named for the Gate, not dropped unsaid.
                let ended = match self.changes(files.as_ref(), &id, &laid, false) {
                    Ok((_, lost)) => FolderEnded { lost, ..FolderEnded::default() },
                    Err(refused) => FolderEnded { not_read: Some(refused.why.to_string()), ..FolderEnded::default() },
                };
                match self.end_lease(files.as_ref(), &id) {
                    Ok(cleanup_owed) => self.folders_ended.push((laid.lease, FolderEnded { cleanup_owed, ..ended })),
                    Err(refused) => drop(first.get_or_insert(refused)),
                }
                continue;
            }
            let dir = dir_of(&id.to_hex());
            let paths: BTreeSet<&str> = laid.entries.iter().filter(|e| gone(&e.row)).map(|e| e.relative_path.as_str()).collect();
            let reach = || -> Result<(), Refusal> {
                for path in walk(files.as_ref(), &dir)? {
                    let holds_erased = paths.contains(path.as_str())
                        || (!erased.is_empty()
                            && files.hash_beneath(&dir, &path).map_err(|e| io("hash a folder's file", e))?.is_some_and(|h| erased.contains(&h)));
                    if holds_erased {
                        files.remove_beneath(&dir, &path).map_err(|e| io("remove an erased file from a folder", e))?;
                    }
                }
                Ok(())
            };
            match reach() {
                Ok(()) if !paths.is_empty() => emptied.push((id, laid)),
                Ok(()) => {}
                Err(refused) => drop(first.get_or_insert(refused)),
            }
        }
        if let Some(refused) = first {
            self.folder_bytes.erased_owed.extend(erased);
            return Err(refused);
        }
        for (id, laid) in emptied {
            let laid = Laid { entries: laid.entries.into_iter().filter(|e| !gone(&e.row)).collect(), lease: laid.lease };
            let manifest = core_rows::form::encode(&laid).map_err(|e| Refusal::new(crate::words::IO, format!("the manifest has no stored form: {e}")))?;
            write_whole(files.as_ref(), FOLDERS, &format!("{}.lease", id.to_hex()), &manifest)?;
            self.folders.insert(id, laid);
        }
        self.folder_bytes.erased_owed.clear();
        Ok(())
    }

    /// The folders that a delete of their own row ended since the last call (after a commit, or at
    /// an open that finished such an end), each with the holder's changes that were dropped: the
    /// Gate names them in the erase's receipt.
    pub fn take_folders_ended(&mut self) -> Vec<(FolderLease, FolderEnded)> {
        std::mem::take(&mut self.folders_ended)
    }

    /// The place on disk of the live folder of `lease`, for the host's mount through the Gate (join
    /// J5). Only the holder of the write handle gets it; it is never handed to a body.
    pub fn folder_place(&self, lease: &FolderLease) -> Result<PathBuf, Refusal> {
        let (files, id, _) = self.live_folder(lease)?;
        let root = files.folder().ok_or_else(|| Refusal::new(folder_words::NO_DISK, "this store keeps no files on a disk"))?;
        Ok(root.join(dir_of(&id.to_hex())))
    }

    /// Every live lease with its manifest, in id order: what a salvage job looks through.
    pub fn folder_leases(&self) -> Vec<(FolderLease, Vec<FolderEntry>)> {
        self.folders.values().map(|laid| (laid.lease.clone(), laid.entries.clone())).collect()
    }

    /// Every file of a live folder that holds bytes of the row `row`: laid from it, or holding the
    /// bytes of a blob the row uses now, of an entry laid from it, or of bytes an erase has not yet
    /// removed from every folder. Empty once an erase of the row reached every folder: the Gate
    /// reports the erase done only then.
    pub fn folder_copies_of(&self, row: &RowKey) -> Result<Vec<(FolderLease, String)>, Refusal> {
        if self.folders.is_empty() {
            return Ok(Vec::new());
        }
        let files = self.folder_files()?;
        let mut hashes: BTreeSet<BlobHash> = hold(self.state()).blob_rows.get(row).cloned().unwrap_or_default();
        hashes.extend(self.folders.values().flat_map(|l| l.entries.iter()).filter(|e| e.row == *row).map(|e| e.hash));
        hashes.extend(self.folder_bytes.erased_owed.iter().copied());
        let mut out = Vec::new();
        for (id, laid) in &self.folders {
            let dir = dir_of(&id.to_hex());
            for path in walk(files.as_ref(), &dir)? {
                let laid_from_row = laid.entries.iter().any(|e| e.row == *row && e.relative_path == path);
                let holds = laid_from_row
                    || files.hash_beneath(&dir, &path).map_err(|e| io("hash a folder's file", e))?.is_some_and(|h| hashes.contains(&h));
                if holds {
                    out.push((laid.lease.clone(), path));
                }
            }
        }
        Ok(out)
    }
}
