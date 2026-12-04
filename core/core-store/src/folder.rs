//! A materialized folder (need G38): plain files laid on this machine's disk for one row, one
//! machine and one try, from bytes the Store already keeps, and collected back as staged digests.
//!
//! THE RULE OF THIS FILE: the Store reads inside a folder only while it is QUIESCENT, which is a
//! fact the host hands down ([`WriteHandle::suspend_folder`]: every process of the holder is
//! killed or frozen), never one the Store assumes, not even at an open. A folder whose holder may
//! run is not walked, not read and not changed: a save or an end of it refuses with
//! [`folder_words::HOLDER_NOT_STOPPED`]. So nothing here races a holder inside a writable tree.
//!
//! An erase of a row revokes every lease that names it (laid from it, or its own row), whole:
//! [`WriteHandle::folder_copies_of`] names those leases until each is ended, and the Gate ends
//! one by stopping its holder, saving what it keeps ([`WriteHandle::collect_folder`] leaves the
//! erased row's copies out) and calling [`WriteHandle::revoke_folder`], which removes the WHOLE
//! tree by its name in the Store's own folder. No file is picked out of a tree.
//!
//! What it can NOT reach: the place on disk is handed only to the holder of the [`crate::WriteHandle`]
//! (the Gate), never to a body; the opaque handle a pack sees and the host's mount are the Gate's
//! (join J5). Nothing here reads a Setting or judges who may see a row: the Gate does, before.

use crate::engine::hold;
use crate::files::{BlobFiles, StoreFiles, io, write_whole};
use crate::{BlobHash, RowKey, WriteHandle};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{PURPOSE_FOLDER_LEASE, folder_words};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;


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
/// `lost`: of a lease an erase revoked, the files the save does not stage because they are not
/// at a laid path of a standing row (a new or renamed file may hold an erased row's bytes, edited).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderDelta {
    pub staged: Vec<FolderEntry>,
    pub removed: Vec<FolderEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
}

/// The report of an ended lease ([`crate::WriteHandle::revoke_folder`]): the lease ended; its
/// bytes are gone from the disk unless [`FolderEnded::cleanup_owed`] says why they are still there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderEnded {
    /// The paths the holder changed or added whose bytes the Store keeps nowhere (no row uses
    /// them, no act holds them staged): lost with this end, and, of a lease an erase revoked,
    /// every file not at a laid path of a standing row ([`FolderDelta::lost`]). A save bound
    /// before the end loses none. What goes with an erased row (its file, a copy of its bytes, a
    /// new file of an erased lease's own row) is erased, and not named.
    pub lost: Vec<String>,
    /// Set when the folder could not be read in full: what it lost is not named, for this reason.
    pub not_read: Option<String>,
    /// Set when the lease ended but its bytes could not be removed yet, for this reason: the
    /// cleanup is owed on disk and [`crate::WriteHandle::finish_owed_folders`] (a tick, the next
    /// open) finishes it.
    pub cleanup_owed: Option<String>,
}

/// The folder beside the store's files that holds every materialized folder, the Store's own (a
/// holder is given one `<id>/` and nothing beside it): `<id>/` is one folder's files, `<id>.lease`
/// the manifest of a live lease, `<id>.owed` the same manifest once the folder's removal is owed
/// (a lay not finished, an ended lease: ONE rename flips a lease between the two), and
/// [`ERASE_DEBT`] the debt of every erase not yet done in every folder.
const FOLDERS: &str = "folders";

/// The debt of the erases not yet done in every folder, by erased row (need G38): written durably
/// BEFORE the change that deletes a row lands, a row's part removed only once its erase is done.
const ERASE_DEBT: &str = "erase-debt";

/// The debt of the erases not yet done in every folder, as kept on disk ([`ERASE_DEBT`]) and in
/// the handle: written durably BEFORE the change that erases a row lands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EraseDebt {
    /// By erased row: the bytes the row used, or that a folder was laid with from it, when its
    /// erase was asked. No commit binds these bytes without an act's own staging. A row of the
    /// same key put back later is another row: its debt stays until the erase is done.
    rows: BTreeMap<RowKey, BTreeSet<BlobHash>>,
    /// By erased row with bytes: every lease live on this machine at its erase (a holder may
    /// have copied the bytes from another's tree: nothing here isolates two holders). The row's
    /// debt waits until each has ended.
    waits_for: BTreeMap<RowKey, BTreeSet<Id>>,
    /// The leases an erase revoked (laid from the erased row, or its own row): never mounted
    /// nor resumed again, and saved only at their laid paths of standing rows, until their end.
    revoked: BTreeSet<Id>,
}

impl EraseDebt {
    fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.waits_for.is_empty() && self.revoked.is_empty()
    }

    /// True when an unpaid erase names `hash`.
    pub(crate) fn owes(&self, hash: &BlobHash) -> bool {
        self.rows.values().any(|owed| owed.contains(hash))
    }
}

/// What the folders of a write handle track beside the manifests of the live leases.
#[derive(Debug, Default)]
pub(crate) struct FolderBytes {
    /// The debt of every erase not done ([`EraseDebt`]): the same as [`ERASE_DEBT`] on disk,
    /// which is written first.
    pub(crate) erased_owed: EraseDebt,
    /// The bytes the last save of a live lease staged, by lease: the save's OWN hold, apart from
    /// any act's ([`WriteHandle::stage_blob`]). Given back by the lease's next save or its end,
    /// never by a commit of another act that binds the same bytes; an erase takes its bytes back.
    pub(crate) stagings: BTreeMap<Id, BTreeSet<BlobHash>>,
    /// Folders whose removal is owed, by the hex of their id, with the manifest when it could be
    /// read: carriers until their tree is gone.
    pub(crate) owed_trees: BTreeMap<String, Option<Laid>>,
    /// The live leases whose holder the host stopped: only these are read. Empty at every open.
    pub(crate) stopped: BTreeSet<Id>,
    /// Owed trees whose end (the rename to `.owed`) is not known durable: a power cut could bring
    /// their live manifest back, so the tree is not removed until a flush of the folder succeeds.
    pub(crate) unflushed: BTreeSet<String>,
    /// Trees whose live manifest could not be read at the open: their holder may run, so the
    /// tree is not removed until the host says it is stopped ([`WriteHandle::unread_folder_stopped`]).
    pub(crate) unread_live: BTreeSet<String>,
}

/// The manifest of one folder, as kept on disk beside it and in the handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Laid {
    lease: FolderLease,
    entries: Vec<FolderEntry>,
}

impl Laid {
    /// Every row the folder holds bytes of: the rows it was laid from, and its own.
    fn rows(&self) -> impl Iterator<Item = &RowKey> {
        self.entries.iter().map(|e| &e.row).chain([&self.lease.row])
    }
}

fn dir_of(hex: &str) -> String {
    format!("{FOLDERS}/{hex}")
}

fn live_manifest(hex: &str) -> String {
    format!("{FOLDERS}/{hex}.lease")
}

fn owed_manifest(hex: &str) -> String {
    format!("{FOLDERS}/{hex}.owed")
}

fn manifest_form(laid: &Laid) -> Result<Vec<u8>, Refusal> {
    core_rows::form::encode(laid).map_err(|e| Refusal::new(crate::words::IO, format!("the manifest has no stored form: {e}")))
}

fn flush_folders(files: &dyn StoreFiles) -> Result<(), Refusal> {
    files.flush_folder(FOLDERS).map_err(|e| io("flush the folder of folders", e))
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

/// Removes the tree of the folder `hex` as a unit, by its name in the Store's own folder, then
/// its manifest under either name, durably. Nothing in the tree is read, so nothing a holder left
/// in it changes what goes; a failure at any step leaves the removal owed for a tick or an open.
fn finish_cleanup(files: &dyn StoreFiles, hex: &str) -> Result<(), Refusal> {
    files.remove_tree(&dir_of(hex)).map_err(|e| io("remove a folder's bytes", e))?;
    for manifest in [owed_manifest(hex), live_manifest(hex)] {
        files.remove(&manifest).map_err(|e| io("remove a folder's manifest", e))?;
    }
    flush_folders(files)
}

/// Writes the debt of the erases durably ([`ERASE_DEBT`]); an empty debt removes the file, durably.
fn write_debt(files: &dyn StoreFiles, debt: &EraseDebt) -> Result<(), Refusal> {
    if debt.is_empty() {
        files.remove(&format!("{FOLDERS}/{ERASE_DEBT}")).map_err(|e| io("remove the debt of the erases", e))?;
        return flush_folders(files);
    }
    let form = core_rows::form::encode(debt).map_err(|e| Refusal::new(crate::words::IO, format!("the debt of the erases has no stored form: {e}")))?;
    files.make_folder(FOLDERS).map_err(|e| io("make the folder of folders", e))?;
    write_whole(files, FOLDERS, ERASE_DEBT, &form)
}

/// The path a walk gave, as the text of an entry a later lay takes, or the refusal of a save that
/// cannot name it (not UTF-8, or a backslash in a part).
fn named(path: &Path) -> Result<&str, Refusal> {
    let text = path.to_str().ok_or_else(|| {
        Refusal::new(
            folder_words::PATH_ESCAPES,
            format!("the file {:?} has a name that is not UTF-8: a save cannot name it (rename it, then save again)", path.to_string_lossy()),
        )
    })?;
    check_path(text).map(|()| text)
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

    /// [`Self::live_folder`], only once the host said its holder is stopped: the one door to
    /// every read inside a folder.
    fn quiescent_folder(&self, lease: &FolderLease) -> Result<(Arc<dyn StoreFiles>, Id, Laid), Refusal> {
        let found = self.live_folder(lease)?;
        if !self.folder_bytes.stopped.contains(&found.1) {
            return Err(Refusal::new(folder_words::HOLDER_NOT_STOPPED, "the host has not stopped this folder's holder; a folder a holder may write is not read"));
        }
        Ok(found)
    }

    /// The manifests of every folder still on disk: the live leases and the owed trees that have one.
    fn manifests(&self) -> impl Iterator<Item = &Laid> {
        self.folders.values().chain(self.folder_bytes.owed_trees.values().flatten())
    }

    /// The erased rows: each row of the debt (put back or not: a row of that key put back later
    /// is another row) and each row a manifest names that does not stand; and the debt's bytes
    /// that no row uses now: the erased bytes.
    fn erased_now(&self) -> (BTreeSet<RowKey>, BTreeSet<BlobHash>) {
        let state = hold(self.state());
        let debt = &self.folder_bytes.erased_owed;
        let unstanding = self.manifests().flat_map(Laid::rows).filter(|row| !state.rows.contains_key(*row));
        let gone: BTreeSet<RowKey> = unstanding.chain(debt.rows.keys()).cloned().collect();
        let erased = debt.rows.values().flatten().filter(|h| !state.blob_uses.contains_key(*h)).copied().collect();
        (gone, erased)
    }

    /// The bytes any folder on disk was laid with from one of `rows`.
    pub(crate) fn laid_hashes_of(&self, rows: &BTreeSet<&RowKey>) -> Vec<BlobHash> {
        self.manifests().flat_map(|l| l.entries.iter()).filter(|e| rows.contains(&e.row)).map(|e| e.hash).collect()
    }

    /// True when a folder, an owed tree or an unpaid debt could carry erased bytes.
    pub(crate) fn folders_may_carry(&self) -> bool {
        !self.folders.is_empty() || !self.folder_bytes.owed_trees.is_empty() || !self.folder_bytes.erased_owed.is_empty()
    }

    /// Lays the folder of `lease` on this machine (`here`, the host's machine id handed down by the
    /// Gate): every entry's bytes COPIED from the blob `hash` that the row `row` uses now, so a
    /// change in the folder never reaches a file the Store keeps. Refused when `lease.machine` is
    /// not `here` or a live folder of the row is lent under another lease
    /// ([`folder_words::NOT_YOUR_LEASE`]), a path escapes the folder or two clash (also two the
    /// disk takes for one name, in any part: a volume blind to case), a source is not admitted,
    /// the lease's folder is laid already, or these files cannot walk a folder from held handles
    /// (before any file is made). The manifest is written as an owed removal before the first
    /// byte, every folder made is flushed, and one rename then makes the lease live: a crash
    /// while laying leaves nothing at the next open, and a lay that answered is on the disk whole.
    /// Files and folders are the owner's alone. The new lease is NOT quiescent: no holder runs
    /// yet, but only the host says so. It can NOT reach a byte that no row of the manifest uses,
    /// nor a place outside the store's folder.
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
        if !files.exists(FOLDERS).map_err(|e| io("look for the folder of folders", e))? {
            files.make_folder(FOLDERS).map_err(|e| io("make the folder of folders", e))?;
            files.flush_folder("").map_err(|e| io("flush the store's folder", e))?;
        }
        // A removal of this lease's folder still owed goes first: nothing old is laid over.
        if self.folder_bytes.owed_trees.contains_key(&hex) {
            finish_cleanup(files.as_ref(), &hex)?;
            self.folder_bytes.owed_trees.remove(&hex);
        }
        // Files that cannot walk a folder from held handles could lay it and never save it.
        files.walk_beneath(&dir).map_err(|e| io("act on a folder from held handles", e))?;
        let laid = Laid { lease: lease.clone(), entries: entries.to_vec() };
        write_whole(files.as_ref(), FOLDERS, &format!("{hex}.owed"), &manifest_form(&laid)?)?;
        self.folder_bytes.owed_trees.insert(hex.clone(), Some(laid.clone()));
        let lay = || -> Result<(), Refusal> {
            let clash = |path: &str| Refusal::new(folder_words::PATHS_CLASH, format!("the disk takes {path:?} for the name of another entry"));
            files.make_folder(&dir).map_err(|e| io("make a folder", e))?;
            let mut made = BTreeSet::new();
            for entry in entries {
                let mut parts: Vec<&str> = entry.relative_path.split('/').collect();
                let name = parts.pop().unwrap_or_default();
                let mut at = dir.clone();
                for part in parts {
                    at = format!("{at}/{part}");
                    // A fresh tree holds only what this lay made: a name it finds is a second spelling the disk folds.
                    if made.insert(at.clone()) {
                        if files.exists(&at).map_err(|e| io("look for a folder", e))? {
                            return Err(clash(&entry.relative_path));
                        }
                        files.make_folder(&at).map_err(|e| io("make a folder", e))?;
                    }
                }
                let path = format!("{at}/{name}");
                if files.exists(&path).map_err(|e| io("look for a file", e))? {
                    return Err(clash(&entry.relative_path));
                }
                let too_large = || Refusal::new(folder_words::FILE_TOO_LARGE, format!("the file {:?} is over {} bytes; it is not laid", entry.relative_path, crate::FOLDER_FILE_MOST));
                // The bound is asked of the sealed file first: a source over it is never read into memory.
                if BlobFiles::sealed_over(files.as_ref(), &entry.hash, crate::FOLDER_FILE_MOST) {
                    return Err(too_large());
                }
                let bytes = self.inner_blob(&entry.hash)?.ok_or_else(|| {
                    Refusal::new(folder_words::NOT_ADMITTED, format!("the bytes of {:?} are not kept on this machine", entry.relative_path))
                })?;
                if bytes.len() as u64 > crate::FOLDER_FILE_MOST {
                    return Err(too_large());
                }
                files.write_new(&path, &bytes).map_err(|e| io("lay a folder's file", e))?;
            }
            // Each folder that got a name is flushed, a child before its parent, before the lease is live.
            for at in made.iter().rev().chain([&dir]) {
                files.flush_folder(at).map_err(|e| io("flush a laid folder", e))?;
            }
            files.rename(&owed_manifest(&hex), &live_manifest(&hex)).map_err(|e| io("make a lease live", e))?;
            flush_folders(files.as_ref())
        };
        if let Err(refused) = lay() {
            // What is laid goes now, or at the next open; a manifest already made live is owed
            // again first, and the tree is removed only once that is durable.
            let owed_again = match files.rename(&live_manifest(&hex), &owed_manifest(&hex)) {
                Ok(()) => flush_folders(files.as_ref()).is_ok(),
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            };
            if !owed_again {
                self.folder_bytes.unflushed.insert(hex.clone());
            } else if finish_cleanup(files.as_ref(), &hex).is_ok() {
                self.folder_bytes.owed_trees.remove(&hex);
            }
            return Err(refused);
        }
        self.folder_bytes.owed_trees.remove(&hex);
        self.folders.insert(id, laid);
        Ok(())
    }

    /// The host's fact, handed down by the Gate (join J5): every process of the holder of `lease`
    /// is stopped (killed or frozen by the host's supervisor) and stays so until
    /// [`Self::resume_folder`]. The Store cannot check it and never assumes it: it is kept in the
    /// handle only, so after an open every folder waits for it again. It can NOT stop a process.
    pub fn suspend_folder(&mut self, lease: &FolderLease) -> Result<(), Refusal> {
        let (_, id, _) = self.live_folder(lease)?;
        self.folder_bytes.stopped.insert(id);
        Ok(())
    }

    /// The host is about to let the holder of `lease` run again: from now on the folder is not
    /// read. Refused for a lease an erase revoked ([`folder_words::REVOKED_BY_ERASE`]) until its end.
    pub fn resume_folder(&mut self, lease: &FolderLease) -> Result<(), Refusal> {
        let (_, id, laid) = self.live_folder(lease)?;
        self.not_revoked(&id, &laid)?;
        self.folder_bytes.stopped.remove(&id);
        Ok(())
    }

    /// Refuses a lease an erase revoked, as the debt on disk records it (a row of the erased key
    /// put back later does not lift it), or one that names a row which does not stand.
    fn not_revoked(&self, id: &Id, laid: &Laid) -> Result<(), Refusal> {
        let state = hold(self.state());
        if self.folder_bytes.erased_owed.revoked.contains(id) || laid.rows().any(|row| !state.rows.contains_key(row)) {
            return Err(Refusal::new(folder_words::REVOKED_BY_ERASE, "a row this folder holds bytes of is erased; the lease is saved and ended, not served"));
        }
        Ok(())
    }

    /// Stages what the holder changed in the quiescent folder of `lease` and answers the delta.
    /// Moves no pointer and commits nothing: the Gate's commit binds the staged digests, which
    /// this save holds until the lease's next save or its end (bind before either). A save refused
    /// part way gives back what it staged. A file whose name is not UTF-8 or holds a backslash
    /// refuses the save ([`folder_words::PATH_ESCAPES`]), as does one over
    /// [`crate::FOLDER_FILE_MOST`] bytes or with a second name: none is left out unsaid. Of a
    /// lease an erase revoked, the copies of the erased row are left out: a file laid from it, a
    /// file holding exactly its bytes, and, when the lease's own row is erased, every new file;
    /// and every other file not at a laid path of a standing row is named in
    /// [`FolderDelta::lost`], not staged (it may hold the erased bytes, edited).
    /// It can NOT read a link or a file outside the folder, nor a folder whose holder may run.
    pub fn collect_folder(&mut self, lease: &FolderLease) -> Result<FolderDelta, Refusal> {
        self.inner_alive()?;
        let (files, id, laid) = self.quiescent_folder(lease)?;
        let (delta, staged) = self.changes(files.as_ref(), &id, &laid, true)?;
        let before = self.folder_bytes.stagings.insert(id, staged).unwrap_or_default();
        // A file of the last save that cannot be removed now refuses no save: the next open sweeps it.
        let _ = self.release_stagings(before);
        Ok(delta)
    }

    /// The changes of a quiescent folder against its manifest, with the bytes it staged when
    /// `stage`. Refused part way, it gives back what it staged.
    fn changes(&mut self, files: &dyn StoreFiles, id: &Id, laid: &Laid, stage: bool) -> Result<(FolderDelta, BTreeSet<BlobHash>), Refusal> {
        let mut staged = BTreeSet::new();
        match self.changes_staging(files, id, laid, stage, &mut staged) {
            Ok(delta) => Ok((delta, staged)),
            Err(refused) => {
                let _ = self.release_stagings(staged);
                Err(refused)
            }
        }
    }

    fn changes_staging(&mut self, files: &dyn StoreFiles, id: &Id, laid: &Laid, stage: bool, staged: &mut BTreeSet<BlobHash>) -> Result<FolderDelta, Refusal> {
        let dir = dir_of(&id.to_hex());
        let (gone, erased) = self.erased_now();
        let revoked = self.folder_bytes.erased_owed.revoked.contains(id);
        // A lease laid after an erase, from a row of that key put back, saves that row's files:
        // the erased row is gone only for a lease the erase revoked, or while no row stands.
        let standing: BTreeSet<RowKey> = {
            let state = hold(self.state());
            laid.rows().filter(|row| state.rows.contains_key(*row)).cloned().collect()
        };
        let gone = |row: &RowKey| gone.contains(row) && (revoked || !standing.contains(row));
        let laid_at: BTreeMap<&str, &FolderEntry> = laid.entries.iter().map(|e| (e.relative_path.as_str(), e)).collect();
        let mut delta = FolderDelta::default();
        let mut seen = BTreeSet::new();
        for path in files.walk_beneath(&dir).map_err(|e| io("list a folder's files", e))? {
            let text = named(&path)?;
            let read = files.read_beneath(&dir, &path).map_err(|e| match e.kind() {
                std::io::ErrorKind::FileTooLarge => {
                    Refusal::new(folder_words::FILE_TOO_LARGE, format!("the file {text:?} is over {} bytes; it is not read", crate::FOLDER_FILE_MOST))
                }
                _ => io("read a folder's file", e),
            });
            let Some(bytes) = read? else { continue };
            seen.insert(text.to_string());
            let hash = BlobHash::of(&bytes);
            let source = laid_at.get(text);
            let row = source.map_or(&laid.lease.row, |e| &e.row);
            if source.is_some_and(|e| e.hash == hash) || gone(row) || erased.contains(&hash) {
                continue;
            }
            // Of a revoked lease only a laid path of a standing row is saved: any other file may
            // hold the erased row's bytes, edited, and is named, not staged.
            if revoked && source.is_none() {
                delta.lost.push(text.to_string());
                continue;
            }
            if stage {
                staged.insert(self.stage_for_folder(&bytes)?);
            }
            delta.staged.push(FolderEntry { relative_path: text.to_string(), row: row.clone(), hash });
        }
        delta.removed = laid.entries.iter().filter(|e| !seen.contains(e.relative_path.as_str()) && !gone(&e.row)).cloned().collect();
        Ok(delta)
    }

    /// Gives back a save's hold on each of `hashes`: the staged file goes when no other hold
    /// keeps it and no row uses it. Each is tried; the first refusal is given after the others ran.
    fn release_stagings(&mut self, hashes: impl IntoIterator<Item = BlobHash>) -> Result<(), Refusal> {
        let refused: Vec<Refusal> = hashes.into_iter().filter_map(|hash| self.release_folder_staging(&hash).err()).collect();
        refused.into_iter().next().map_or(Ok(()), Err)
    }

    /// Ends the quiescent lease and removes its WHOLE tree. One rename of the manifest is the end:
    /// refused, the lease stands and nothing changed; done, the lease is ended whatever fails
    /// after it (a flush, the removal), which the report says ([`FolderEnded::cleanup_owed`]) and
    /// a tick or the next open finishes, the tree a carrier in [`Self::folder_copies_of`] until
    /// then. The end gives back the holds of the lease's last save: what the Gate did not bind
    /// before is named in [`FolderEnded::lost`], never dropped unsaid. It can NOT end a lease
    /// whose holder may run ([`folder_words::HOLDER_NOT_STOPPED`]).
    pub fn revoke_folder(&mut self, lease: &FolderLease) -> Result<FolderEnded, Refusal> {
        self.inner_alive()?;
        let (files, id, laid) = self.quiescent_folder(lease)?;
        let hex = id.to_hex();
        let holds = self.folder_bytes.stagings.remove(&id).unwrap_or_default();
        let mut ended = match self.changes(files.as_ref(), &id, &laid, false) {
            Ok((delta, _)) => {
                let kept = |hash: &BlobHash| self.held_staged(hash) || hold(self.state()).blob_uses.contains_key(hash);
                let mut lost: Vec<String> = delta.staged.into_iter().filter(|e| !kept(&e.hash)).map(|e| e.relative_path).chain(delta.lost).collect();
                lost.sort();
                FolderEnded { lost, ..FolderEnded::default() }
            }
            Err(refused) => FolderEnded { not_read: Some(refused.why.to_string()), ..FolderEnded::default() },
        };
        if let Err(e) = files.rename(&live_manifest(&hex), &owed_manifest(&hex)) {
            self.folder_bytes.stagings.insert(id, holds);
            return Err(io("end a lease", e));
        }
        self.folders.remove(&id);
        self.folder_bytes.stopped.remove(&id);
        self.folder_bytes.owed_trees.insert(hex.clone(), Some(laid));
        // The tree goes only once the end is durable: a power cut must not bring the lease back over a partial tree.
        let flushed = flush_folders(files.as_ref());
        if flushed.is_err() {
            self.folder_bytes.unflushed.insert(hex.clone());
        }
        match flushed.and_then(|()| finish_cleanup(files.as_ref(), &hex)) {
            Ok(()) => drop(self.folder_bytes.owed_trees.remove(&hex)),
            Err(refused) => ended.cleanup_owed = Some(refused.why.to_string()),
        }
        let _ = self.release_stagings(holds);
        // The last lease that named an erased row is gone: its debt goes now, or at a tick.
        let _ = self.reach_folders();
        Ok(ended)
    }

    /// Finishes what the folders still owe, without reading inside any: the removal of every
    /// owed tree, the bytes a save staged that an erase took back, and the debt of each erase
    /// that is done. Refused with the first failure, or with [`folder_words::ERASE_OWED`] while
    /// an erase waits (for the Gate to stop a holder and end its lease, say). The open of a store
    /// calls it and opens even when it refuses (a holder must not keep the vault shut); the Gate
    /// calls it at a tick until [`Self::folder_copies_of`] of an erased row is empty.
    pub fn finish_owed_folders(&mut self) -> Result<(), Refusal> {
        self.inner_alive()?;
        if self.folder_files().is_err() {
            return Ok(());
        }
        self.reach_folders()
    }

    /// At open, for the writer: reads the debt of the erases, takes the live leases from their
    /// manifests (none quiescent: the host says so again) and owes the removal of every other
    /// folder: one whose removal was owed, one whose manifest cannot be read, one no manifest
    /// names. Then finishes what is owed ([`Self::finish_owed_folders`]). Only a manifest or a
    /// debt that cannot be read off the disk, or a debt that cannot be decoded, refuses the open.
    pub(crate) fn open_folders(&mut self) -> Result<(), Refusal> {
        let Ok(files) = self.folder_files() else { return Ok(()) };
        if !files.exists(FOLDERS).map_err(|e| io("look for the folder of folders", e))? {
            return Ok(());
        }
        if let Some(stored) = files.read(&format!("{FOLDERS}/{ERASE_DEBT}")).map_err(|e| io("read the debt of the erases", e))? {
            self.folder_bytes.erased_owed = core_rows::form::decode(&stored)
                .map_err(|e| Refusal::new(crate::words::DAMAGED, format!("the debt of the erases cannot be read: {e}")))?;
        }
        for name in files.list(FOLDERS).map_err(|e| io("list the folder of folders", e))? {
            let (hex, live) = match (name.strip_suffix(".lease"), name.strip_suffix(".owed")) {
                (Some(hex), _) => (hex, true),
                (_, Some(hex)) => (hex, false),
                _ if name.ends_with(".tmp") => {
                    let _ = files.remove(&format!("{FOLDERS}/{name}"));
                    continue;
                }
                _ => continue,
            };
            let stored = files.read(&format!("{FOLDERS}/{name}")).map_err(|e| io("read a folder's manifest", e))?.unwrap_or_default();
            match core_rows::form::decode::<Laid>(&stored).ok().filter(|laid| laid.lease.id().to_hex() == hex) {
                Some(laid) if live => drop(self.folders.insert(laid.lease.id(), laid)),
                // A live manifest that cannot be read names no lease to serve, but its holder may
                // run: the tree is owed, and removed only once the host says it is stopped.
                None if live => {
                    self.folder_bytes.unread_live.insert(hex.to_string());
                    self.folder_bytes.owed_trees.insert(hex.to_string(), None);
                }
                laid => drop(self.folder_bytes.owed_trees.insert(hex.to_string(), laid)),
            }
        }
        for hex in files.list_folders(FOLDERS).map_err(|e| io("list the folder of folders", e))? {
            if !self.folders.keys().any(|id| id.to_hex() == hex) {
                self.folder_bytes.owed_trees.entry(hex).or_insert(None);
            }
        }
        let _ = self.reach_folders();
        Ok(())
    }

    /// Records on disk, BEFORE a change that erases `rows` (deletes them, and does not put them
    /// back) lands, the debt of their erase: each row with the bytes it uses now and the bytes
    /// any folder was laid with from it; the leases that name it, revoked; and, for a row with
    /// bytes, every lease live now, which the debt waits for (only while a folder, an owed tree
    /// or a debt could carry them). Refused when the debt cannot be made durable: the change
    /// then does not land.
    pub(crate) fn owe_erase(&mut self, rows: &BTreeSet<RowKey>) -> Result<(), Refusal> {
        if rows.is_empty() || !self.folders_may_carry() {
            return Ok(());
        }
        let mut debt = self.folder_bytes.erased_owed.clone();
        {
            let state = hold(self.state());
            for row in rows {
                let laid = self.manifests().flat_map(|l| l.entries.iter()).filter(|e| e.row == *row).map(|e| e.hash);
                let bytes = debt.rows.entry(row.clone()).or_default();
                bytes.extend(state.blob_rows.get(row).into_iter().flatten().copied().chain(laid));
                if !bytes.is_empty() && !self.folders.is_empty() {
                    debt.waits_for.entry(row.clone()).or_default().extend(self.folders.keys().copied());
                }
                debt.revoked.extend(self.folders.iter().filter(|(_, l)| l.rows().any(|r| r == row)).map(|(id, _)| *id));
            }
        }
        write_debt(self.folder_files()?.as_ref(), &debt)?;
        self.folder_bytes.erased_owed = debt;
        Ok(())
    }

    /// What an erase does on its own, reading inside no folder: the bytes a save staged that are
    /// erased now are taken back from the save (their file goes unless an act holds it or a row
    /// uses it); the removal of every owed tree is tried again; and the debt of a row goes from
    /// the disk once its erase is done: no folder still on disk names the row, no owed tree is
    /// unnamed, and no file of its bytes stays that neither a row uses nor an act holds. A live
    /// lease that names an erased row is NOT touched: it stays, named by
    /// [`Self::folder_copies_of`], until the Gate ends it. Called after every commit that deletes
    /// a row, at the end of a lease, at a tick and at open.
    pub(crate) fn reach_folders(&mut self) -> Result<(), Refusal> {
        let (_, erased) = self.erased_now();
        for holds in self.folder_bytes.stagings.values_mut() {
            holds.retain(|hash| !erased.contains(hash));
        }
        let mut first = self.release_stagings(erased.iter().copied()).err();
        let Ok(files) = self.folder_files() else { return first.map_or(Ok(()), Err) };
        if !self.folder_bytes.unflushed.is_empty() {
            match flush_folders(files.as_ref()) {
                Ok(()) => self.folder_bytes.unflushed.clear(),
                Err(refused) => drop(first.get_or_insert(refused)),
            }
        }
        for hex in self.folder_bytes.owed_trees.keys().cloned().collect::<Vec<_>>() {
            // A tree whose end is not durable, or whose holder may run, waits.
            if self.folder_bytes.unflushed.contains(&hex) || self.folder_bytes.unread_live.contains(&hex) {
                continue;
            }
            match finish_cleanup(files.as_ref(), &hex) {
                Ok(()) => drop(self.folder_bytes.owed_trees.remove(&hex)),
                Err(refused) => drop(first.get_or_insert(refused)),
            }
        }
        let unnamed = self.folder_bytes.owed_trees.values().any(Option::is_none);
        let mut debt = self.folder_bytes.erased_owed.clone();
        debt.revoked.retain(|id| self.folders.contains_key(id));
        debt.waits_for.retain(|_, ids| {
            ids.retain(|id| self.folders.contains_key(id));
            !ids.is_empty()
        });
        // A file a stat cannot see is taken as there: the debt fails closed.
        let on_disk = |h: &BlobHash| !self.act_holds(h) && BlobFiles::may_be_on_disk(files.as_ref(), h);
        let rows = std::mem::take(&mut debt.rows);
        debt.rows = rows
            .into_iter()
            .filter(|(row, hashes)| {
                unnamed
                    || debt.waits_for.contains_key(row)
                    || self.manifests().any(|l| l.rows().any(|r| r == row))
                    || hashes.iter().any(|h| erased.contains(h) && on_disk(h))
            })
            .collect();
        if debt != self.folder_bytes.erased_owed {
            match write_debt(files.as_ref(), &debt) {
                Ok(()) => self.folder_bytes.erased_owed = debt,
                Err(refused) => drop(first.get_or_insert(refused)),
            }
        }
        match first {
            Some(refused) => Err(refused),
            None if !self.folder_bytes.erased_owed.is_empty() || !self.folder_bytes.owed_trees.is_empty() => {
                Err(Refusal::new(folder_words::ERASE_OWED, "a folder that holds bytes of an erased row still stands; stop its holder and end its lease"))
            }
            None => Ok(()),
        }
    }

    /// The place on disk of the live folder of `lease`, for the host's mount through the Gate (join
    /// J5). Only the holder of the write handle gets it; it is never handed to a body, and not
    /// for a lease an erase revoked.
    pub fn folder_place(&self, lease: &FolderLease) -> Result<PathBuf, Refusal> {
        let (files, id, laid) = self.live_folder(lease)?;
        self.not_revoked(&id, &laid)?;
        let root = files.folder().ok_or_else(|| Refusal::new(folder_words::NO_DISK, "this store keeps no files on a disk"))?;
        Ok(root.join(dir_of(&id.to_hex())))
    }

    /// The places of the trees whose live manifest could not be read at the open, in name order:
    /// the Store knows no lease for them, so the host names each by the place it mounted
    /// ([`Self::unread_folder_stopped`]). Until then each stays on disk and every proof of an
    /// erase is refused. Empty after an open that read every manifest.
    pub fn unread_folder_places(&self) -> Vec<PathBuf> {
        let Some(root) = self.files().and_then(|files| files.folder().map(Path::to_path_buf)) else { return Vec::new() };
        self.folder_bytes.unread_live.iter().map(|hex| root.join(dir_of(hex))).collect()
    }

    /// The host's fact for a tree of [`Self::unread_folder_places`]: every process that held it is
    /// stopped. A tick then removes it. Refused with [`folder_words::NO_FOLDER`] for any other
    /// place. It can NOT reach a tree whose manifest was read, nor stop a process.
    pub fn unread_folder_stopped(&mut self, place: &Path) -> Result<(), Refusal> {
        let found = self.unread_folder_places().iter().zip(self.folder_bytes.unread_live.iter()).find(|(at, _)| at.as_path() == place).map(|(_, hex)| hex.clone());
        let hex = found.ok_or_else(|| Refusal::new(folder_words::NO_FOLDER, "no tree with an unread manifest is at this place"))?;
        self.folder_bytes.unread_live.remove(&hex);
        Ok(())
    }

    /// Every live lease with its manifest, in id order: what a salvage job looks through.
    pub fn folder_leases(&self) -> Vec<(FolderLease, Vec<FolderEntry>)> {
        self.folders.values().map(|laid| (laid.lease.clone(), laid.entries.clone())).collect()
    }

    /// The proof of an erase, read from the manifests and the debt alone: every lease whose
    /// folder is still on disk (live, or ended with its removal owed) and holds bytes of the row
    /// `row`, laid from it or its own, and every lease live at its erase while a folder held its
    /// bytes (a holder may have copied them from another's tree: nothing here isolates holders).
    /// Empty once every such folder is gone and the row's debt is paid: the Gate reports the
    /// erase done only then. Refused while a folder no manifest names is on disk, or while only
    /// staged bytes of the row are left to remove ([`folder_words::ERASE_OWED`]): a tick removes both.
    pub fn folder_copies_of(&self, row: &RowKey) -> Result<Vec<FolderLease>, Refusal> {
        if self.folder_bytes.owed_trees.values().any(Option::is_none) {
            return Err(Refusal::new(folder_words::ERASE_OWED, "a folder no manifest names is still on disk; a tick removes it"));
        }
        let waits = self.folder_bytes.erased_owed.waits_for.get(row);
        let holds = |id: Id, l: &Laid| l.rows().any(|r| r == row) || waits.is_some_and(|ids| ids.contains(&id));
        let live = self.folders.iter().map(|(id, l)| (*id, l));
        let owed = self.folder_bytes.owed_trees.values().flatten().map(|l| (l.lease.id(), l));
        let leases: Vec<FolderLease> = live.chain(owed).filter(|(id, l)| holds(*id, l)).map(|(_, l)| l.lease.clone()).collect();
        if leases.is_empty() && self.folder_bytes.erased_owed.rows.contains_key(row) {
            return Err(Refusal::new(folder_words::ERASE_OWED, "staged bytes of the erased row are not removed yet; a tick removes them"));
        }
        Ok(leases)
    }
}
