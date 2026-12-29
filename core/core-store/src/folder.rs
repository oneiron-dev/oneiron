//! Materialized folders: legacy manifests and the versioned journal for split-volume
//! workspaces. A holder publishes the target under its slot lock before laying bytes.
//!
//! THE RULE OF THIS FILE: the holder of a live folder may run, so nothing here walks it, reads
//! inside it or changes it, not even at an open.
//!
//! An erase of a row revokes every lease that names it (laid from it, or its own row), whole:
//! [`WriteHandle::folder_copies_of`] names those leases while their folder is on the disk. A
//! folder whose removal is owed goes at the next open: the WHOLE tree, by its name in the Store's
//! own folder. No file is picked out of a tree.
//!
//! Nothing here reads a Setting or judges who may see a row: the Gate does, before.

use crate::engine::read_lock;
use crate::files::{BlobFiles, StoreFiles, io, write_whole};
use crate::{BlobHash, RowKey, WriteHandle};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::store::{PURPOSE_FOLDER_LEASE, folder_words};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Who a folder is lent to: the row that owns it (a workspace's area), on which machine, for which
/// try.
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
pub(crate) struct FolderEntry {
    pub relative_path: String,
    pub row: RowKey,
    pub hash: BlobHash,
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
    /// The leases an erase revoked (laid from the erased row, or its own row), until their end.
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
    /// Folders whose removal is owed, by the hex of their id, with the manifest when it could be
    /// read: carriers until their tree is gone.
    pub(crate) owed_trees: BTreeMap<String, Option<Laid>>,
    /// Trees whose live manifest could not be read at the open: their holder may run, so the
    /// tree is not removed.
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

fn flush_folders(files: &dyn StoreFiles) -> Result<(), Refusal> {
    files.flush_folder(FOLDERS).map_err(|e| io("flush the folder of folders", e))
}

/// Removes the tree of the folder `hex` as a unit, by its name in the Store's own folder, then
/// its manifest under either name, durably. Nothing in the tree is read, so nothing a holder left
/// in it changes what goes; a failure at any step leaves the removal owed.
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

impl WriteHandle {
    /// The store's files when they keep a folder on disk.
    fn folder_files(&self) -> Result<Arc<dyn StoreFiles>, Refusal> {
        match self.files() {
            Some(files) if files.folder().is_some() => Ok(files.clone()),
            _ => Err(Refusal::new(folder_words::NO_DISK, "this store keeps no files on a disk; it lays no folder")),
        }
    }

    /// The manifests of every folder still on disk: the live leases and the owed trees that have one.
    fn manifests(&self) -> impl Iterator<Item = &Laid> {
        self.folders.values().chain(self.folder_bytes.owed_trees.values().flatten())
    }

    /// The erased bytes: those of the debt that no row uses now.
    fn erased_now(&self) -> BTreeSet<BlobHash> {
        let state = read_lock(self.state()).with_own_fault();
        self.folder_bytes
            .erased_owed
            .rows
            .values()
            .flatten()
            .filter(|h| state.try_uses_of(h).is_ok_and(|uses| uses == 0))
            .copied()
            .collect()
    }

    /// True when a folder, an owed tree or an unpaid debt could carry erased bytes.
    pub(crate) fn folders_may_carry(&self) -> bool {
        !self.folders.is_empty() || !self.folder_bytes.owed_trees.is_empty() || !self.folder_bytes.erased_owed.is_empty()
    }

    /// At open, for the writer: reads the debt of the erases, takes the live leases from their
    /// manifests and owes the removal of every other folder: one whose removal was owed, one
    /// whose manifest cannot be read, one no manifest names. Then finishes what is owed
    /// ([`Self::reach_folders`]). Only a manifest or a debt that cannot be read off the disk, or a
    /// debt that cannot be decoded, refuses the open.
    pub(crate) fn open_folders(&mut self) -> Result<(), Refusal> {
        let Ok(files) = self.folder_files() else { return Ok(()) };
        let has_folders = files
            .exists(FOLDERS)
            .map_err(|e| io("look for the folder of folders", e))?;
        let has_workspaces = files
            .exists(WORKSPACES)
            .map_err(|e| io("look for the folder of workspaces", e))?;
        if !has_folders && !has_workspaces {
            return Ok(());
        }
        if has_folders {
            self.load_folders(files.as_ref())?;
        }
        self.reach_folders();
        Ok(())
    }

    fn load_folders(&mut self, files: &dyn StoreFiles) -> Result<(), Refusal> {
        if let Some(stored) = files
            .read(&format!("{FOLDERS}/{ERASE_DEBT}"))
            .map_err(|e| io("read the debt of the erases", e))?
        {
            self.folder_bytes.erased_owed = core_rows::form::decode(&stored).map_err(|e| {
                Refusal::new(
                    crate::words::DAMAGED,
                    format!("the debt of the erases cannot be read: {e}"),
                )
            })?;
        }
        for name in files
            .list(FOLDERS)
            .map_err(|e| io("list the folder of folders", e))?
        {
            let (hex, live) = match (name.strip_suffix(".lease"), name.strip_suffix(".owed")) {
                (Some(hex), _) => (hex, true),
                (_, Some(hex)) => (hex, false),
                _ if name.ends_with(".tmp") => {
                    let _ = files.remove(&format!("{FOLDERS}/{name}"));
                    continue;
                }
                _ => continue,
            };
            let stored = files
                .read(&format!("{FOLDERS}/{name}"))
                .map_err(|e| io("read a folder's manifest", e))?
                .unwrap_or_default();
            match core_rows::form::decode::<Laid>(&stored)
                .ok()
                .filter(|laid| laid.lease.id().to_hex() == hex)
            {
                Some(laid) if live => drop(self.folders.insert(laid.lease.id(), laid)),
                // A live manifest that cannot be read names no lease, but its holder may run: the
                // tree is owed and not removed.
                None if live => {
                    self.folder_bytes.unread_live.insert(hex.to_string());
                    self.folder_bytes.owed_trees.insert(hex.to_string(), None);
                }
                laid => drop(self.folder_bytes.owed_trees.insert(hex.to_string(), laid)),
            }
        }
        for hex in files
            .list_folders(FOLDERS)
            .map_err(|e| io("list the folder of folders", e))?
        {
            if !self.folders.keys().any(|id| id.to_hex() == hex) {
                self.folder_bytes.owed_trees.entry(hex).or_insert(None);
            }
        }
        Ok(())
    }

    /// Records on disk, BEFORE a change that erases `rows` (deletes them, and does not put them
    /// back) lands, the debt of their erase: each row with the bytes it uses now and the bytes
    /// any folder was laid with from it; the leases that name it, revoked; and, for a row with
    /// bytes, every lease live now, which the debt waits for (only while a folder, an owed tree
    /// or a debt could carry them). Refused when the debt cannot be made durable: the change
    /// then does not land.
    pub(crate) fn owe_erase(&mut self, rows: &BTreeSet<RowKey>) -> Result<(), Refusal> {
        if rows.is_empty() {
            return Ok(());
        }
        let Ok(files) = self.folder_files() else { return Ok(()) };
        let (_catalog, slots) = workspace_inventory(files.as_ref())
            .map_err(|e| io("read the workspace inventory", e))?;
        if slots.is_empty() && !self.folders_may_carry() {
            return Ok(());
        }
        let mut debt = self.folder_bytes.erased_owed.clone();
        {
            let state = read_lock(self.state()).with_own_fault();
            for row in rows {
                let laid = self.manifests().flat_map(|l| l.entries.iter()).filter(|e| e.row == *row).map(|e| e.hash);
                let bytes = debt.rows.entry(row.clone()).or_default();
                bytes.extend(state.try_blobs_of(row)?.into_iter().flatten().chain(laid));
                for slot in slots.iter().filter(|s| s.holds(row)) {
                    bytes.extend(slot.lineage.get(row).into_iter().flatten().copied());
                    debt.revoked.insert(slot.slot_id);
                    debt.waits_for.entry(row.clone()).or_default().insert(slot.slot_id);
                }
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

    /// What an erase does on its own, reading inside no folder: the file of erased bytes goes
    /// unless an act holds it or a row uses it; the removal of every owed tree is tried again; and
    /// the debt of a row goes from the disk once its erase is done: no folder still on disk names
    /// the row, no owed tree is unnamed, and no file of its bytes stays that neither a row uses nor
    /// an act holds. What fails here stays owed. A live lease that names an erased row is NOT
    /// touched: it stays, named by [`Self::folder_copies_of`]. Called after every commit that
    /// deletes a row and at open.
    pub(crate) fn reach_folders(&mut self) {
        if !self.seam_alive() {
            return;
        }
        let erased = self.erased_now();
        for hash in &erased {
            let _ = self.release_folder_staging(hash);
        }
        if !self.seam_alive() {
            return;
        }
        let Ok(files) = self.folder_files() else { return };
        for hex in self.folder_bytes.owed_trees.keys().cloned().collect::<Vec<_>>() {
            // A tree whose holder may run waits.
            if !self.folder_bytes.unread_live.contains(&hex) && finish_cleanup(files.as_ref(), &hex).is_ok() {
                self.folder_bytes.owed_trees.remove(&hex);
            }
        }
        let unnamed = self.folder_bytes.owed_trees.values().any(Option::is_none);
        let mut debt = self.folder_bytes.erased_owed.clone();
        let Ok((_catalog, mut slots)) = workspace_inventory(files.as_ref()) else { return };
        settle_workspaces(files.as_ref(), &debt, &mut slots);
        debt.revoked.retain(|id| {
            self.folders.contains_key(id) || slots.iter().any(|s| {
                s.slot_id == *id && debt.rows.keys().any(|r| s.holds(r))
            })
        });
        debt.waits_for.retain(|row, ids| {
            ids.retain(|id| self.folders.contains_key(id)
                || slots.iter().any(|s| s.slot_id == *id && s.holds(row)));
            !ids.is_empty()
        });
        // A file a stat cannot see is taken as there: the debt fails closed.
        let on_disk = |h: &BlobHash| {
            !self.act_holds(h) && (BlobFiles::may_be_on_disk(files.as_ref(), h) || self.may_keep_large(h))
        };
        let rows = std::mem::take(&mut debt.rows);
        debt.rows = rows
            .into_iter()
            .filter(|(row, hashes)| {
                unnamed
                    || debt.waits_for.contains_key(row)
                    || slots.iter().any(|s| s.holds(row))
                    || self.manifests().any(|l| l.rows().any(|r| r == row))
                    || hashes.iter().any(|h| erased.contains(h) && on_disk(h))
            })
            .collect();
        if debt != self.folder_bytes.erased_owed && write_debt(files.as_ref(), &debt).is_ok() {
            self.folder_bytes.erased_owed = debt;
        }
    }

    /// The proof of an erase, read from the manifests and the debt alone: every lease whose
    /// folder is still on disk (live, or ended with its removal owed) and holds bytes of the row
    /// `row`, laid from it or its own, and every lease live at its erase while a folder held its
    /// bytes (a holder may have copied them from another's tree: nothing here isolates holders).
    /// Empty once every such folder is gone and the row's debt is paid: the Gate reports the
    /// erase done only then. Refused while a folder no manifest names is on disk, or while only
    /// staged bytes of the row are left to remove ([`folder_words::ERASE_OWED`]).
    pub fn folder_copies_of(&self, row: &RowKey) -> Result<Vec<FolderLease>, Refusal> {
        if self.folder_bytes.owed_trees.values().any(Option::is_none) {
            return Err(Refusal::new(
                folder_words::ERASE_OWED,
                "a folder no manifest names is still on disk",
            ));
        }
        let waits = self.folder_bytes.erased_owed.waits_for.get(row);
        let holds = |id: Id, l: &Laid| l.rows().any(|r| r == row) || waits.is_some_and(|ids| ids.contains(&id));
        let live = self.folders.iter().map(|(id, l)| (*id, l));
        let owed = self.folder_bytes.owed_trees.values().flatten().map(|l| (l.lease.id(), l));
        let mut leases: Vec<_> = live.chain(owed)
            .filter(|(id, l)| holds(*id, l)).map(|(_, l)| l.lease.clone()).collect();
        if let Ok(files) = self.folder_files() {
            let (_catalog, slots) = workspace_inventory(files.as_ref())
                .map_err(|e| io("read the workspace inventory", e))?;
            leases.extend(slots.into_iter().filter(|s| s.holds(row)).map(|s| s.lease));
        }
        if leases.is_empty() && self.folder_bytes.erased_owed.rows.contains_key(row) {
            return Err(Refusal::new(
                folder_words::ERASE_OWED,
                "staged bytes of the erased row are not removed yet; the next open removes them",
            ));
        }
        Ok(leases)
    }
}

use crate::files::{VolumePlacement, WORKSPACES, WorkspaceJournal};
use std::io as disk;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterializedFile {
    pub source: RowKey,
    pub hash: BlobHash,
    pub mtime_ns: u64,
}

/// Only a verified, idle tree is disposable. A process death while a guest could
/// write leaves a Running lease for the host to checkpoint, not a clean tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceState {
    Laying,
    Clean,
    Running,
    Dirty,
    Rescued(BlobHash),
    Retired,
}

/// Metadata only. `lease.id()` links this slot to EraseDebt. Lineage outlives
/// individual paths: warm targets may contain bytes from *earlier* generations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterializationLeaseV1 {
    pub schema_version: u8,
    pub lease: FolderLease,
    pub root_id: Id,
    pub slot_id: Id,
    pub trust_domain: Id,
    pub placement: VolumePlacement,
    pub tree_digest: BlobHash,
    pub ledger: BTreeMap<String, MaterializedFile>,
    pub lineage: BTreeMap<RowKey, BTreeSet<BlobHash>>,
    pub prior_build_completion_ns: u64,
    pub state: WorkspaceState,
}

impl MaterializationLeaseV1 {
    pub fn new(
        lease: FolderLease,
        root_id: Id,
        trust_domain: Id,
        placement: VolumePlacement,
    ) -> Self {
        Self {
            schema_version: 1,
            slot_id: lease.id(),
            lease,
            root_id,
            trust_domain,
            placement,
            tree_digest: BlobHash::of(&[]),
            ledger: BTreeMap::new(),
            lineage: BTreeMap::new(),
            prior_build_completion_ns: 0,
            state: WorkspaceState::Laying,
        }
    }

    pub fn root(&self) -> std::path::PathBuf {
        self.placement.slot(self.slot_id)
    }

    pub fn record(&mut self, ledger: BTreeMap<String, MaterializedFile>) -> disk::Result<()> {
        for file in ledger.values() {
            self.lineage
                .entry(file.source.clone())
                .or_default()
                .insert(file.hash);
        }
        let tree: Vec<_> = ledger
            .iter()
            .map(|(path, file)| (path, file.hash))
            .collect();
        self.tree_digest = BlobHash::of(&postcard::to_allocvec(&tree).map_err(disk::Error::other)?);
        self.ledger = ledger;
        Ok(())
    }

    fn holds(&self, row: &RowKey) -> bool {
        &self.lease.row == row || self.lineage.contains_key(row)
    }

    fn valid(&self) -> bool {
        self.schema_version == 1
            && self.slot_id == self.lease.id()
            && self.ledger.values().all(|f| {
                self.lineage
                    .get(&f.source)
                    .is_some_and(|h| h.contains(&f.hash))
            })
    }

    fn decode(bytes: &[u8], hex: &str) -> disk::Result<Self> {
        let item: Self =
            core_rows::form::decode(bytes).map_err(|_| disk::ErrorKind::InvalidData)?;
        if !item.valid() || item.slot_id.to_hex() != hex {
            return Err(disk::ErrorKind::InvalidData.into());
        }
        Ok(item)
    }

    /// A lightweight client needs neither a build mount nor a blob reader.
    pub fn metadata(vault: &Path, slot: Id) -> disk::Result<Option<Self>> {
        let hex = slot.to_hex();
        match std::fs::read(vault.join(WORKSPACES).join(format!("{hex}.v1"))) {
            Ok(bytes) => Self::decode(&bytes, &hex).map(Some),
            Err(e) if e.kind() == disk::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn inventory(vault: &Path) -> disk::Result<Vec<Self>> {
        let mut leases = Vec::new();
        let directory = vault.join(WORKSPACES);
        if !directory.try_exists()? {
            return Ok(leases);
        }
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(hex) = name.to_str().and_then(|s| s.strip_suffix(".v1")) {
                leases.push(Self::decode(&std::fs::read(entry.path())?, hex)?);
            }
        }
        leases.sort_by_key(|v| v.slot_id);
        Ok(leases)
    }
}

impl WorkspaceJournal {
    pub fn read(&self) -> disk::Result<Option<MaterializationLeaseV1>> {
        MaterializationLeaseV1::metadata(self.directory.parent().unwrap(), self.slot)
    }

    pub fn erased(&self) -> disk::Result<BTreeMap<RowKey, BTreeSet<BlobHash>>> {
        let file = self
            .directory
            .parent()
            .unwrap()
            .join(FOLDERS)
            .join(ERASE_DEBT);
        match std::fs::read(file) {
            Ok(bytes) => core_rows::form::decode::<EraseDebt>(&bytes)
                .map(|d| d.rows)
                .map_err(|_| disk::ErrorKind::InvalidData.into()),
            Err(e) if e.kind() == disk::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e),
        }
    }

    /// An idle clean layer or a layer whose loss the host explicitly authorized.
    pub fn retire(&self, lease: &mut MaterializationLeaseV1) -> disk::Result<()> {
        lease.state = WorkspaceState::Retired;
        self.publish(lease)?;
        let _catalog = Self::catalog(&self.directory)?;
        self.finish(&lease.placement)
    }

    /// Completes a previously published `Retired` transition after an interruption
    /// between publishing `Retired` and deleting the workspace files.
    pub fn finish_retired(&self, lease: &MaterializationLeaseV1) -> disk::Result<()> {
        if lease.state != WorkspaceState::Retired || lease.slot_id != self.slot || !lease.valid() {
            return Err(disk::ErrorKind::InvalidInput.into());
        }
        let _catalog = Self::catalog(&self.directory)?;
        let Some(stored) = self.read()? else {
            return Err(disk::ErrorKind::NotFound.into());
        };
        if stored.state != WorkspaceState::Retired || stored.placement != lease.placement {
            return Err(disk::ErrorKind::InvalidInput.into());
        }
        self.finish(&lease.placement)
    }

    pub fn publish(&self, lease: &MaterializationLeaseV1) -> disk::Result<()> {
        if lease.slot_id != self.slot || !lease.valid() {
            return Err(disk::ErrorKind::InvalidInput.into());
        }
        lease.placement.verify(self.directory.parent().unwrap())?;
        let _catalog = Self::catalog(&self.directory)?;
        if let Some(old) = self.read()?
            && (old.placement != lease.placement
                || old.root_id != lease.root_id
                || old.trust_domain != lease.trust_domain)
        {
            return Err(disk::Error::other("workspace identity changed"));
        }
        if matches!(
            lease.state,
            WorkspaceState::Running | WorkspaceState::Laying
        ) && self.erased()?.keys().any(|row| lease.holds(row))
        {
            return Err(disk::Error::other("workspace lease revoked by erase"));
        }
        let bytes = core_rows::form::encode(lease).map_err(|_| disk::ErrorKind::InvalidData)?;
        self.replace(&bytes)
    }
}

/// The catalog lock is short lived. A slot lock is only ever tried while it is
/// held, so neither an erase nor a runner waits on the other to end its lease.
fn workspace_inventory(
    files: &dyn StoreFiles,
) -> disk::Result<(Option<std::fs::File>, Vec<MaterializationLeaseV1>)> {
    let Some(vault) = files.folder() else {
        return Ok((None, vec![]));
    };
    if !files.exists(WORKSPACES)? {
        return Ok((None, vec![]));
    }
    let held = WorkspaceJournal::catalog(&vault.join(WORKSPACES))?;
    let leases = MaterializationLeaseV1::inventory(vault)?;
    Ok((Some(held), leases))
}

fn settle_workspaces(
    files: &dyn StoreFiles,
    debt: &EraseDebt,
    leases: &mut Vec<MaterializationLeaseV1>,
) {
    let Some(vault) = files.folder() else {
        return;
    };
    leases.retain(|lease| {
        let revoked = debt.rows.keys().any(|r| lease.holds(r));
        if lease.state != WorkspaceState::Retired
            && !(revoked && matches!(lease.state, WorkspaceState::Clean | WorkspaceState::Laying))
        {
            return true;
        }
        WorkspaceJournal::acquire(vault, lease.slot_id)
            .and_then(|held| held.finish(&lease.placement))
            .is_err()
    });
}
