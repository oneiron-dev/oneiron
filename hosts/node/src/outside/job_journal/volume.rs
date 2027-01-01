//! A job bound to one mapped volume.
//!
//! The journal judges the volume with the pack's own plan (`pack_gpu_jobs::fleet::disk`), on a map it has probed
//! under its lock, beside every lease it holds. Only then is the intent written, with the lease in the same image,
//! and only then does the manager hear of the job. The bytes are free again when the unit is closed AND its folder
//! is proved empty on the leased volume. A request without a [`Selection`] has the scalar of [`Facts::free_disk`],
//! as it always had.

use super::{Environment, Error, Facts, Job, Journal, Locked, Record, Request, State, UnitManager};
use core_base::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::Signature;
use pack_gpu_jobs::fleet::Snapshot as Map;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::disk::{Hold, Lease, On, Verdict, Why, lane_of, selected};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};

/// Signs a request with the selection behind it: neither is a start without the other.
pub const START_ON_VOLUME: Purpose = Purpose::new("host.job.start_on_volume");

/// The place that a placement leased for its job, the volume that place was, and for whom the disks were judged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub place: Id,
    pub volume: Id,
    /// The place of the job's order. `None`: a launch that does not say it, which is judged for the lane of the leased
    /// disk. That is no byte of the form, so what was signed before the place was carried is signed still.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lane_at_the_end"
    )]
    pub lane: Option<Place>,
}

/// The form is positional and has no word for "no more fields": a last field that does not read is absent.
fn lane_at_the_end<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Place>, D::Error> {
    Ok(Option::deserialize(from).unwrap_or(None))
}

impl Selection {
    /// What the requirements of a launch select. `None`: a launch that has the scalar alone.
    pub fn of(require: &[Name]) -> Option<Self> {
        let (place, volume) = selected(require)?;
        let lane = lane_of(require);
        Some(Self {
            place,
            volume,
            lane,
        })
    }

    fn is_held_by(&self, lease: &Lease) -> bool {
        self.place == lease.place && self.volume == lease.volume
    }
}

/// What a job holds of a volume, from before its launch until its folder there is proved empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeLease {
    pub lease: Lease,
    /// The one folder the payload is written to: that of the job's key, under the leased place as the map of
    /// `lease.generation` has it.
    pub root: PathBuf,
}

/// The host's own reading of its volumes. The journal asks under its lock and keeps no answer for the next question.
pub trait Volumes {
    /// Every mapped place, measured now; a map that is too old is told as stale. `booked` counts the keys that the
    /// map's load or its folders name, and no other. A host that has its scalar alone answers [`Error::NoAnswer`].
    fn probe(&self) -> Result<Map, Error>;
    /// The absolute folder that is `place` in the map just probed.
    fn root(&self, place: Id) -> Result<PathBuf, Error>;
    /// True only when `folder` was looked for on its mounted volume and is not there, or holds nothing.
    fn is_empty(&self, folder: &Path) -> Result<bool, Error>;
}

/// Why no lease stands on the map of now: a volume that is full, one that is not the leased one, or one that nobody
/// can vouch for.
fn refusal(verdict: Verdict) -> Error {
    match verdict {
        Verdict::NoAnswer(Why::Moved) => Error::Moved,
        Verdict::NoAnswer(_) => Error::NoAnswer,
        Verdict::NoRoom | Verdict::Fits => Error::Capacity,
    }
}

impl VolumeLease {
    /// `lease` with its folder, as the map just probed has it.
    fn rooted(lease: Lease, volumes: &dyn Volumes) -> Result<Self, Error> {
        let place = volumes.root(lease.place)?;
        if !place.is_absolute() {
            return Err(Error::Invalid);
        }
        let root = place.join(lease.key.to_hex());
        Ok(Self { lease, root })
    }
}

impl Journal {
    /// Starts a signed job on the volume that its placement leased. The same start again finds the job that stands,
    /// with its lease addressed in the map of now.
    pub fn start_on(
        &self,
        req: &Request,
        selection: &Selection,
        signature: &Signature,
        env: &dyn Environment,
        volumes: &dyn Volumes,
        manager: &dyn UnitManager,
    ) -> Result<Record, Error> {
        let mut locked = self.lock()?;
        let facts = locked.authorize_start(req, Some(selection), signature, env)?;
        if let Some(record) = locked.snapshot.record(req.key) {
            return match (record.state, record.volume) {
                (State::Closed, _) => Err(Error::Closed),
                (_, Some(held)) if selection.is_held_by(&held.lease) => {
                    locked.address(req.key, volumes)
                }
                _ => Err(Error::Conflict),
            };
        }
        locked.check_fit(req, facts, Some(selection))?;
        let lease = locked.lease(req, selection, volumes)?;
        locked.snapshot.volumes.insert(req.key, lease);
        locked.launch(req, manager)
    }

    /// How a job stands and where: its unit as [`Journal::status`] tells it, its lease addressed in the map of now.
    /// The lease is over once the unit is closed and its folder is proved empty on the leased volume.
    pub fn status_on(
        &self,
        key: Id,
        manager: &dyn UnitManager,
        volumes: &dyn Volumes,
    ) -> Result<Option<Record>, Error> {
        let mut locked = self.lock()?;
        let unit = locked.status(key, manager)?;
        if unit.as_ref().is_none_or(|record| record.volume.is_none()) {
            return Ok(unit);
        }
        let record = locked.address(key, volumes)?;
        if record.state == State::Closed
            && let Some(held) = &record.volume
            && volumes.is_empty(&held.root)?
        {
            locked.snapshot.volumes.remove(&key);
            locked.sync()?;
        }
        Ok(locked.snapshot.record(key))
    }
}

impl Locked<'_> {
    /// The map as it is now. One of another machine, one too old, or one from before a lease that stands here is no
    /// answer: after a restart nothing is addressed through what the machine was.
    fn probe(&self, volumes: &dyn Volumes) -> Result<Map, Error> {
        let map = volumes.probe()?;
        let held = self.snapshot.volumes.values();
        let newest = held.map(|held| held.lease.generation).max();
        let passed = newest > Some(Generation::of(&map.stamp));
        if map.stamp.machine != self.snapshot.machine.id() || map.stale || passed {
            return Err(Error::NoAnswer);
        }
        Ok(map)
    }

    /// Everything promised here: each lease on its volume and, on the scratch, every live job that has none.
    fn holds(&self) -> Vec<Hold> {
        let volumes = &self.snapshot.volumes;
        let by_scalar = |job: &&Job| job.live() && !volumes.contains_key(&job.request.key);
        let jobs = self.snapshot.jobs.values().filter(by_scalar);
        let on_scratch = jobs.map(|job| Hold {
            key: job.request.key,
            on: On::Scratch,
            bytes: job.request.disk_bytes,
        });
        let leased = volumes.values().map(|held| held.lease.hold());
        leased.chain(on_scratch).collect()
    }

    /// The lease of a job that is about to start, judged as its placement was: on the leased volume alone, and for the
    /// place of its order, whose scratch keeps its own reserve too. The leased disk may be of a wider lane, which has
    /// the scratches of others as well.
    fn lease(
        &self,
        req: &Request,
        selection: &Selection,
        volumes: &dyn Volumes,
    ) -> Result<VolumeLease, Error> {
        let map = self.probe(volumes)?;
        let mut mounts = map.places.iter().map(|disk| &disk.mount);
        let leased = mounts.find(|mount| mount.id == selection.place);
        let lane = selection.lane.or(leased.map(|mount| mount.lane));
        let asked = Lease {
            key: req.key,
            machine: self.snapshot.machine.id(),
            place: selection.place,
            volume: selection.volume,
            generation: Generation::of(&map.stamp),
            bytes: req.disk_bytes,
            scratch: false,
        };
        let lease = asked.renewed(Some(&map), &self.holds(), lane.as_ref());
        VolumeLease::rooted(lease.map_err(refusal)?, volumes)
    }

    /// The lease of `key` in the map of now, written when that is another map than before. The place may have come
    /// back as another volume: then nothing is addressed through it, and the lease stands as it was.
    fn address(&mut self, key: Id, volumes: &dyn Volumes) -> Result<Record, Error> {
        let map = self.probe(volumes)?;
        let held = self.snapshot.volumes.get(&key).ok_or(Error::Invalid)?;
        let lease = held.lease.addressed(&map).map_err(Verdict::NoAnswer);
        let now = VolumeLease::rooted(lease.map_err(refusal)?, volumes)?;
        if *held != now {
            self.snapshot.volumes.insert(key, now);
            self.sync()?;
        }
        self.snapshot.record(key).ok_or(Error::Invalid)
    }

    /// Takes from the scalar what is leased on the scratch: those bytes are the scratch's as well.
    pub(super) fn charge_scalar(&self, facts: &mut Facts) {
        let leases = self.snapshot.volumes.values().map(|held| &held.lease);
        for lease in leases.filter(|lease| lease.scratch) {
            facts.free_disk = facts.free_disk.saturating_sub(lease.bytes);
        }
    }
}

use crate::outside::step_inputs::{self, Inventory};
use core_store::{
    BlobHash, FolderLease, MaterializationLeaseV1, RowKey, VolumePlacement, WorkspaceJournal,
    WorkspaceState,
};
use pack_sandbox_runner::proposal_receiver::{
    PlacementFailure, WorkspaceCapabilities, WorkspacePlacement, WorkspacePolicy,
};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::DirBuilderExt;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The host supplies authorized rows, not paths to a provider's checkout.
pub type WorkspaceInputs<'a> = BTreeMap<String, (RowKey, &'a [u8])>;
/// Some(empty) is a new empty file, None is a deletion.
pub type DirtyDelta = BTreeMap<String, Option<Vec<u8>>>;

#[derive(Clone, Debug, Default, Serialize)]
pub struct LayStats {
    pub bytes_copied: u64,
    pub files_cloned: u64,
    pub files_written: u64,
    pub files_preserved: u64,
    pub files_removed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum CacheProvenance {
    Cold,
    Verified(BlobHash),
    Replayed(BlobHash),
    Invalidated,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceReport {
    pub slot: Id,
    pub tree: BlobHash,
    pub capabilities: WorkspaceCapabilities,
    pub provenance: CacheProvenance,
    pub cold_ns: u64,
    pub delta_ns: u64,
    pub stats: LayStats,
    pub pressure: Vec<Pressure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Pressure {
    Headroom,
    Enospc,
    CleanReclaimed(Id),
    Erased(Id),
    RescueAck(Id, BlobHash),
    Pinned(Id, String),
    EvictedWithoutRescue(Id, String),
}

#[derive(Debug)]
pub enum WorkspaceError {
    InvalidPolicy,
    Placement(PlacementFailure),
    Dirty(Id),
    Pressure(Vec<Pressure>),
    Io(io::Error),
}

impl From<io::Error> for WorkspaceError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

fn now_ns() -> io::Result<u64> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    u64::try_from(now.as_nanos()).map_err(io::Error::other)
}

fn available(path: &Path) -> io::Result<u64> {
    let stats = rustix::fs::statvfs(path)?;
    Ok((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
}

/// Reserve real blocks *before* admission, separate from both the build and the
/// vault journal's headroom. The reserve is never filled by normal build writes.
fn reserve(lock: &WorkspaceJournal, policy: WorkspacePolicy) -> io::Result<()> {
    let size = policy.rescue_reserve_bytes;
    let path = lock.reservoir().with_extension("reserve");
    let dir = path.parent().unwrap();
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    let old = file.metadata()?.len();
    if old < size {
        if available(dir)?.saturating_sub(policy.headroom_min_bytes) < size - old {
            return Err(io::Error::other(
                "insufficient vault headroom for rescue reserve",
            ));
        }
        #[cfg(target_os = "linux")]
        rustix::fs::fallocate(&file, rustix::fs::FallocateFlags::empty(), old, size - old)?;
        #[cfg(not(target_os = "linux"))]
        {
            use std::io::{Seek, SeekFrom};
            let mut file = &file;
            file.seek(SeekFrom::End(0))?;
            io::copy(
                &mut std::io::Read::take(io::repeat(0), size - old),
                &mut file,
            )?;
        }
    }
    file.set_len(size)?;
    file.sync_all()?;
    File::open(dir)?.sync_all()
}

fn restored(path: &Path, digest: BlobHash) -> io::Result<DirtyDelta> {
    let bytes = fs::read(path)?;
    if BlobHash::of(&bytes) != digest {
        return Err(io::Error::other("rescue digest mismatch"));
    }
    postcard::from_bytes(&bytes).map_err(io::Error::other)
}

/// Release only reserved capacity. A partial write never replaces the previous
/// checkpoint. Re-read through the restore path before publishing an ACK.
fn save(lock: &WorkspaceJournal, delta: &DirtyDelta, limit: u64) -> io::Result<BlobHash> {
    let bytes = postcard::to_allocvec(delta).map_err(io::Error::other)?;
    let len = bytes.len() as u64;
    if len > limit {
        return Err(io::Error::other("rescue reservoir full"));
    }
    let dest = lock.reservoir();
    let reserve = OpenOptions::new()
        .write(true)
        .open(dest.with_extension("reserve"))?;
    let left = reserve.metadata()?.len();
    reserve.set_len(left.min(limit - len))?;
    reserve.sync_all()?;
    let tmp = dest.with_extension("next");
    let mut out = File::create(&tmp)?;
    out.write_all(&bytes)?;
    out.sync_all()?;
    let digest = BlobHash::of(&bytes);
    if restored(&tmp, digest)? != *delta {
        return Err(io::Error::other("rescue did not round trip"));
    }
    fs::rename(tmp, &dest)?;
    File::open(dest.parent().unwrap())?.sync_all()?;
    Ok(digest)
}

/// A short-lived decision from the current Gate, not options accepted from a guest.
pub struct WorkspacePool {
    placement: VolumePlacement,
    policy: WorkspacePolicy,
    startup_pressure: Vec<Pressure>,
}

pub struct Workspace {
    lock: WorkspaceJournal,
    lease: MaterializationLeaseV1,
    policy: WorkspacePolicy,
    report: WorkspaceReport,
}

impl WorkspacePool {
    pub fn open(
        gate: &core_gate::Gate,
        vault: &Path,
        build: &Path,
    ) -> Result<Self, WorkspaceError> {
        let policy = WorkspacePolicy::read(|key| gate.machine_setting_in_force(key))
            .ok_or(WorkspaceError::InvalidPolicy)?;
        let mut pool = Self::placed(policy, vault, build)?;
        pool.startup_pressure = pool.settle()?;
        Ok(pool)
    }

    pub fn startup_pressure(&self) -> &[Pressure] {
        &self.startup_pressure
    }

    fn placed(policy: WorkspacePolicy, vault: &Path, build: &Path) -> Result<Self, WorkspaceError> {
        let beside = vault.join("local-build");
        let root = match policy.placement {
            WorkspacePlacement::SplitBuildVolume => build,
            WorkspacePlacement::VaultBesideStore => {
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(&beside)?;
                &beside
            }
        };
        let placement = VolumePlacement::probe(vault, root)?;
        policy
            .capabilities(placement.split(), false)
            .map_err(WorkspaceError::Placement)?;
        Ok(Self {
            placement,
            policy,
            startup_pressure: Vec::new(),
        })
    }

    fn low(&self) -> io::Result<bool> {
        Ok(available(&self.placement.build)? < self.policy.headroom_min_bytes)
    }

    /// The trust domain and logical root participate in the slot name. No other
    /// slot gets this one's mutable tool directories, seeds or warm targets.
    pub fn materialize(
        &self,
        mut lease: FolderLease,
        root: Id,
        domain: Id,
        inputs: &WorkspaceInputs<'_>,
    ) -> Result<Workspace, WorkspaceError> {
        let placement_tag: &[u8] = match self.policy.placement {
            WorkspacePlacement::SplitBuildVolume => b"split_build_volume",
            WorkspacePlacement::VaultBesideStore => b"vault_beside_store",
        };
        lease.attempt = Id::of(
            Purpose::new("host.workspace.slot"),
            &[
                &lease.attempt.to_stored(),
                &root.to_stored(),
                &domain.to_stored(),
                placement_tag,
                self.placement.build.as_os_str().as_encoded_bytes(),
            ],
        );
        let mut pressure = Vec::new();
        if self.low()? {
            pressure = self.reclaim(Pressure::Headroom)?;
            if self.low()? {
                return Err(WorkspaceError::Pressure(pressure));
            }
        }
        let attempt = || self.checkout(lease.clone(), root, domain, inputs, now_ns()?);
        let mut workspace = match attempt() {
            Err(WorkspaceError::Io(e)) if e.kind() == io::ErrorKind::StorageFull => {
                pressure.extend(self.build_full()?);
                match attempt() {
                    Err(WorkspaceError::Io(e)) if e.kind() == io::ErrorKind::StorageFull => {
                        return Err(WorkspaceError::Pressure(pressure));
                    }
                    next => next?,
                }
            }
            result => result?,
        };
        workspace.report.pressure = pressure;
        Ok(workspace)
    }

    fn checkout(
        &self,
        who: FolderLease,
        root: Id,
        domain: Id,
        inputs: &WorkspaceInputs<'_>,
        now: u64,
    ) -> Result<Workspace, WorkspaceError> {
        let start = Instant::now();
        let lock = WorkspaceJournal::acquire(&self.placement.vault, who.id())?;
        let previous = lock.read()?;
        let cold = previous.is_none();
        let mut lease = previous.unwrap_or_else(|| {
            MaterializationLeaseV1::new(who, root, domain, self.placement.clone())
        });
        if lease.root_id != root
            || lease.trust_domain != domain
            || lease.placement != self.placement
        {
            return Err(WorkspaceError::InvalidPolicy);
        }
        self.placement.verify(&self.placement.vault)?;
        if matches!(
            lease.state,
            WorkspaceState::Dirty | WorkspaceState::Rescued(_) | WorkspaceState::Retired
        ) {
            return Err(WorkspaceError::Dirty(lease.slot_id));
        }
        if cold {
            if lease.root().try_exists()? {
                return Err(io::Error::other("unowned workspace").into());
            }
            lock.publish(&lease)?;
        }
        reserve(&lock, self.policy)?;
        step_inputs::layout(&lease.root())?;
        let reflink = step_inputs::probe_reflink(&lease.root())?;
        let mut capabilities = self
            .policy
            .capabilities(self.placement.split(), reflink)
            .map_err(WorkspaceError::Placement)?;
        let mut seen = match Inventory::scan(&lease.root()) {
            Ok(seen) => seen,
            Err(_) if !cold && lease.state != WorkspaceState::Laying => {
                lease.state = WorkspaceState::Dirty;
                lock.publish(&lease)?;
                return Err(WorkspaceError::Dirty(lease.slot_id));
            }
            Err(e) => return Err(e.into()),
        };
        let mut provenance = CacheProvenance::Cold;
        let mut stats = LayStats::default();
        if !cold && lease.state == WorkspaceState::Laying {
            lock.publish(&lease)?;
            stats = step_inputs::apply(&lease, &seen, &mut capabilities)?;
            seen = Inventory::scan(&lease.root())?;
            provenance = CacheProvenance::Replayed(lease.tree_digest);
        } else if !cold {
            if !seen.dirty(&lease)?.is_empty() {
                lease.state = WorkspaceState::Dirty;
                lock.publish(&lease)?;
                return Err(WorkspaceError::Dirty(lease.slot_id));
            }
            if seen.matches(&lease.ledger) && lease.state == WorkspaceState::Clean {
                provenance = CacheProvenance::Verified(lease.tree_digest);
            } else {
                provenance = CacheProvenance::Invalidated;
                let target = lease.root().join("run/target");
                WorkspaceJournal::remove_tree(&target)?;
                fs::DirBuilder::new().mode(0o700).create(&target)?;
            }
        }
        let floor = now.max(lease.prior_build_completion_ns);
        let target = seen.target(inputs, floor)?;
        if !matches!(provenance, CacheProvenance::Replayed(_)) || target != lease.ledger {
            stage(&lock, &mut lease, target, inputs)?;
            let laid = step_inputs::apply(&lease, &seen, &mut capabilities)?;
            stats.bytes_copied += laid.bytes_copied;
            stats.files_cloned += laid.files_cloned;
            stats.files_written += laid.files_written;
            stats.files_preserved = laid.files_preserved;
            stats.files_removed += laid.files_removed;
        }
        lease.state = WorkspaceState::Clean;
        lock.publish(&lease)?;
        let elapsed = start.elapsed().as_nanos() as u64;
        let report = WorkspaceReport {
            slot: lease.slot_id,
            tree: lease.tree_digest,
            capabilities,
            provenance,
            cold_ns: if cold { elapsed } else { 0 },
            delta_ns: if cold { 0 } else { elapsed },
            stats,
            pressure: Vec::new(),
        };
        Ok(Workspace {
            lock,
            lease,
            policy: self.policy,
            report,
        })
    }
}

/// First link even the incoming seed bytes to erase debt. Once the seed is
/// durable, publish the complete replay target BEFORE changing the worktree.
fn stage(
    lock: &WorkspaceJournal,
    lease: &mut MaterializationLeaseV1,
    target: BTreeMap<String, core_store::MaterializedFile>,
    inputs: &WorkspaceInputs<'_>,
) -> io::Result<()> {
    let mut next = lease.clone();
    next.record(target)?;
    next.state = WorkspaceState::Laying;
    lease.lineage = next.lineage.clone();
    lease.state = WorkspaceState::Laying;
    lock.publish(lease)?;
    step_inputs::seed(&next, inputs)?;
    lock.publish(&next)?;
    *lease = next;
    Ok(())
}

impl Workspace {
    pub fn report(&self) -> &WorkspaceReport {
        &self.report
    }
    pub fn metadata(&self) -> &MaterializationLeaseV1 {
        &self.lease
    }

    pub(crate) fn start_build(&mut self) -> io::Result<PathBuf> {
        if self.lease.state != WorkspaceState::Clean
            || !Inventory::scan(&self.lease.root())?.matches(&self.lease.ledger)
        {
            return Err(io::Error::other("workspace has uncommitted changes"));
        }
        self.lease.state = WorkspaceState::Running;
        self.lock.publish(&self.lease)?;
        Ok(self.lease.root().join("run"))
    }

    /// Called after the fence has reaped the guest, including on a failed build.
    pub fn checkpoint(&mut self) -> io::Result<()> {
        let now = now_ns()?;
        self.lease.prior_build_completion_ns = now.max(self.lease.prior_build_completion_ns);
        let scanned = Inventory::scan(&self.lease.root()).and_then(|seen| seen.dirty(&self.lease));
        match &scanned {
            Ok(delta) => {
                self.lease.state = if delta.is_empty() {
                    WorkspaceState::Clean
                } else {
                    WorkspaceState::Dirty
                };
                self.lock.publish(&self.lease)?;
                if !delta.is_empty()
                    && let Err(e) = save(&self.lock, delta, self.policy.rescue_reserve_bytes)
                {
                    self.report
                        .pressure
                        .push(Pressure::Pinned(self.lease.slot_id, e.to_string()));
                }
            }
            Err(scan_err) => {
                self.lease.state = WorkspaceState::Dirty;
                self.lock.publish(&self.lease)?;
                self.report
                    .pressure
                    .push(Pressure::Pinned(self.lease.slot_id, scan_err.to_string()));
            }
        }
        self.check_headroom(scanned)
    }

    fn check_headroom(&mut self, scanned: io::Result<DirtyDelta>) -> io::Result<()> {
        let pool = WorkspacePool {
            placement: self.lease.placement.clone(),
            policy: self.policy,
            startup_pressure: Vec::new(),
        };
        if !pool.low()? {
            return Ok(());
        }
        self.report
            .pressure
            .extend(pool.reclaim(Pressure::Headroom)?);
        if !pool.low()? {
            return Ok(());
        }
        let event = match scanned {
            Ok(delta) => pool.reclaim_or_pin(&self.lock, &mut self.lease, delta),
            Err(scan_err) if self.policy.evict_on_failed_rescue => {
                retire_or_pin(&self.lock, &mut self.lease, &scan_err)
            }
            Err(_) => return Ok(()),
        };
        self.report.pressure.push(event);
        Ok(())
    }
}

impl WorkspacePool {
    /// Reopen a verified checkpoint without requiring the old volume's worktree.
    pub fn restore(&self, slot: Id) -> io::Result<DirtyDelta> {
        let lock = WorkspaceJournal::acquire(&self.placement.vault, slot)?;
        let lease = lock.read()?.ok_or(io::ErrorKind::NotFound)?;
        if let WorkspaceState::Rescued(digest) = lease.state {
            let mut delta = restored(&lock.reservoir(), digest)?;
            exclude_erased(&lock, &lease, &mut delta)?;
            Ok(delta)
        } else {
            Err(io::Error::other("no acknowledged rescue"))
        }
    }

    /// The caller has persisted the restored bytes; only now can this slot be reused.
    pub fn restored(&self, slot: Id, digest: BlobHash) -> io::Result<()> {
        let lock = WorkspaceJournal::acquire(&self.placement.vault, slot)?;
        let mut lease = lock.read()?.ok_or(io::ErrorKind::NotFound)?;
        if lease.state != WorkspaceState::Rescued(digest) {
            return Err(io::Error::other("wrong rescue acknowledgement"));
        }
        lock.retire(&mut lease)
    }

    /// Report an actual ENOSPC from the build, including one from an external tool.
    pub fn build_full(&self) -> io::Result<Vec<Pressure>> {
        self.reclaim(Pressure::Enospc)
    }

    /// A single ordered pass, skipping active holders. Recheck both state and
    /// inventory under the slot lock: a stale clean label never authorizes loss.
    fn reclaim(&self, cause: Pressure) -> io::Result<Vec<Pressure>> {
        let vault = &self.placement.vault;
        let mut events = vec![cause.clone()];
        let mut dirty = Vec::new();
        let mut unreadable = Vec::new();
        let mut inventory = MaterializationLeaseV1::inventory(vault)?;
        inventory.sort_by_key(|item| (item.placement != self.placement, item.slot_id));
        for item in inventory {
            self.reclaim_item(
                item.slot_id,
                &cause,
                &mut events,
                &mut dirty,
                &mut unreadable,
            )?;
        }
        for (lock, mut lease, delta) in dirty {
            if cause == Pressure::Headroom && !self.low()? {
                break;
            }
            events.push(self.reclaim_or_pin(&lock, &mut lease, delta));
        }
        for (lock, mut lease, err) in unreadable {
            if cause == Pressure::Headroom && !self.low()? {
                break;
            }
            events.push(retire_or_pin(&lock, &mut lease, &err));
        }
        Ok(events)
    }

    fn reclaim_item(
        &self,
        slot_id: Id,
        cause: &Pressure,
        events: &mut Vec<Pressure>,
        dirty: &mut Vec<(WorkspaceJournal, MaterializationLeaseV1, DirtyDelta)>,
        unreadable: &mut Vec<(WorkspaceJournal, MaterializationLeaseV1, io::Error)>,
    ) -> io::Result<()> {
        let vault = &self.placement.vault;
        let Ok(lock) = WorkspaceJournal::acquire(vault, slot_id) else {
            return Ok(());
        };
        let mut lease = match lock.read() {
            Ok(Some(lease)) => lease,
            Ok(None) => return Ok(()),
            Err(e) => {
                events.push(Pressure::Pinned(slot_id, e.to_string()));
                return Ok(());
            }
        };
        if matches!(
            lease.state,
            WorkspaceState::Rescued(_) | WorkspaceState::Laying | WorkspaceState::Retired
        ) {
            return Ok(());
        }
        let same_placement = lease.placement == self.placement;
        if let Err(e) = lease.placement.verify(vault) {
            if same_placement {
                events.push(Pressure::Pinned(lease.slot_id, e.to_string()));
            }
            return Ok(());
        }
        if !same_placement && *cause == Pressure::Headroom && !self.low()? {
            return Ok(());
        }
        match Inventory::scan(&lease.root()).and_then(|seen| seen.dirty(&lease)) {
            Ok(delta) if delta.is_empty() => {
                events.push(self.reclaim_or_pin(&lock, &mut lease, delta));
            }
            Ok(delta) if same_placement => dirty.push((lock, lease, delta)),
            Err(e) if same_placement && self.policy.evict_on_failed_rescue => {
                unreadable.push((lock, lease, e));
            }
            Err(e) if same_placement => {
                events.push(pin_dirty(&lock, &mut lease, &e));
            }
            Ok(_) | Err(_) => {}
        }
        Ok(())
    }

    fn reclaim_or_pin(
        &self,
        lock: &WorkspaceJournal,
        lease: &mut MaterializationLeaseV1,
        delta: DirtyDelta,
    ) -> Pressure {
        let id = lease.slot_id;
        self.reclaim_one(lock, lease, delta)
            .unwrap_or_else(|e| Pressure::Pinned(id, e.to_string()))
    }

    fn reclaim_one(
        &self,
        lock: &WorkspaceJournal,
        lease: &mut MaterializationLeaseV1,
        mut delta: DirtyDelta,
    ) -> io::Result<Pressure> {
        let id = lease.slot_id;
        if delta.is_empty() {
            lock.retire(lease)?;
            return Ok(Pressure::CleanReclaimed(id));
        }
        let erased = exclude_erased(lock, lease, &mut delta)?;
        if delta.is_empty() {
            lock.retire(lease)?;
            return Ok(Pressure::Erased(id));
        }
        // Filtering a verified rescue can only shrink it. The build tree is gone,
        // so a failed rewrite must leave the original acknowledgement in force.
        let acknowledged = matches!(lease.state, WorkspaceState::Rescued(_));
        let limit = if acknowledged {
            lock.reservoir().metadata()?.len()
        } else {
            self.policy.rescue_reserve_bytes
        };
        let digest = match save(lock, &delta, limit) {
            Ok(digest) => digest,
            Err(e) if acknowledged => return Err(e),
            Err(e) if self.policy.evict_on_failed_rescue => {
                lock.retire(lease)?;
                return Ok(Pressure::EvictedWithoutRescue(id, e.to_string()));
            }
            Err(e) => {
                lease.state = WorkspaceState::Dirty;
                lock.publish(lease)?;
                return Ok(Pressure::Pinned(id, e.to_string()));
            }
        };
        lease.state = WorkspaceState::Rescued(digest);
        lock.publish(lease)?;
        lock.remove_build(&lease.placement)?;
        if !erased.is_empty() {
            lease.lineage.retain(|row, _| !erased.contains_key(row));
            lease.ledger.retain(|_, f| !erased.contains_key(&f.source));
            lock.publish(lease)?;
        }
        Ok(Pressure::RescueAck(id, digest))
    }

    /// At restart, finish an ACK or retire interrupted before removal, and rescue the
    /// non-erased edits of revoked builders across any recorded placement. Active slots stay owed.
    pub fn settle(&self) -> io::Result<Vec<Pressure>> {
        let mut evidence = Vec::new();
        for item in MaterializationLeaseV1::inventory(&self.placement.vault)? {
            if let Some(event) = self.settle_slot(item.slot_id) {
                evidence.push(event);
            }
        }
        Ok(evidence)
    }

    fn settle_slot(&self, slot_id: Id) -> Option<Pressure> {
        let vault = &self.placement.vault;
        let lock = WorkspaceJournal::acquire(vault, slot_id).ok()?;
        let mut lease = match lock.read() {
            Ok(Some(lease)) => lease,
            Ok(None) => return None,
            Err(e) => return Some(Pressure::Pinned(slot_id, e.to_string())),
        };
        let erased = match lock.erased() {
            Ok(erased) => erased,
            Err(e) => return Some(Pressure::Pinned(lease.slot_id, e.to_string())),
        };
        let revoked = erased
            .keys()
            .any(|r| lease.lineage.contains_key(r) || lease.lease.row == *r);
        let needs_settlement = matches!(
            lease.state,
            WorkspaceState::Retired | WorkspaceState::Rescued(_)
        ) || (revoked
            && matches!(lease.state, WorkspaceState::Dirty | WorkspaceState::Running));
        if !needs_settlement {
            return None;
        }
        if let Err(e) = lease.placement.verify(vault) {
            return Some(Pressure::Pinned(lease.slot_id, e.to_string()));
        }
        match lease.state {
            WorkspaceState::Retired => Some(match lock.finish_retired(&lease) {
                Ok(()) => Pressure::CleanReclaimed(lease.slot_id),
                Err(e) => Pressure::Pinned(lease.slot_id, e.to_string()),
            }),
            WorkspaceState::Rescued(hash) => self.settle_rescued(&lock, &mut lease, hash, revoked),
            WorkspaceState::Dirty | WorkspaceState::Running if revoked => {
                Some(self.settle_revoked(&lock, &mut lease))
            }
            _ => None,
        }
    }

    fn settle_rescued(
        &self,
        lock: &WorkspaceJournal,
        lease: &mut MaterializationLeaseV1,
        hash: BlobHash,
        revoked: bool,
    ) -> Option<Pressure> {
        let delta = match restored(&lock.reservoir(), hash) {
            Ok(delta) => delta,
            Err(e) => return Some(Pressure::Pinned(lease.slot_id, e.to_string())),
        };
        if let Err(e) = lock.remove_build(&lease.placement) {
            return Some(Pressure::Pinned(lease.slot_id, e.to_string()));
        }
        if !revoked {
            return None;
        }
        Some(self.reclaim_or_pin(lock, lease, delta))
    }

    fn settle_revoked(
        &self,
        lock: &WorkspaceJournal,
        lease: &mut MaterializationLeaseV1,
    ) -> Pressure {
        match Inventory::scan(&lease.root()).and_then(|seen| seen.dirty(lease)) {
            Ok(delta) => self.reclaim_or_pin(lock, lease, delta),
            Err(e) if self.policy.evict_on_failed_rescue => retire_or_pin(lock, lease, &e),
            Err(e) => pin_dirty(lock, lease, &e),
        }
    }
}

fn retire_or_pin(
    lock: &WorkspaceJournal,
    lease: &mut MaterializationLeaseV1,
    cause: &io::Error,
) -> Pressure {
    match lock.retire(lease) {
        Ok(()) => Pressure::EvictedWithoutRescue(lease.slot_id, cause.to_string()),
        Err(err) => Pressure::Pinned(lease.slot_id, err.to_string()),
    }
}

fn pin_dirty(
    lock: &WorkspaceJournal,
    lease: &mut MaterializationLeaseV1,
    cause: &io::Error,
) -> Pressure {
    if lease.state != WorkspaceState::Dirty {
        lease.state = WorkspaceState::Dirty;
        if let Err(pub_err) = lock.publish(lease) {
            return Pressure::Pinned(lease.slot_id, pub_err.to_string());
        }
    }
    Pressure::Pinned(lease.slot_id, cause.to_string())
}

fn exclude_erased(
    lock: &WorkspaceJournal,
    lease: &MaterializationLeaseV1,
    delta: &mut DirtyDelta,
) -> io::Result<BTreeMap<RowKey, std::collections::BTreeSet<BlobHash>>> {
    let erased = lock.erased()?;
    if erased.contains_key(&lease.lease.row) {
        delta.clear();
    }
    if !erased.is_empty() {
        delta.retain(|path, bytes| {
            let source = lease.ledger.get(path).map(|f| &f.source);
            !source.is_some_and(|r| erased.contains_key(r))
                && bytes.as_ref().is_none_or(|b| {
                    let hash = BlobHash::of(b);
                    !erased.values().any(|hashes| hashes.contains(&hash))
                })
        });
    }
    Ok(erased)
}

#[cfg(test)]
pub(in crate::outside) mod workspace_tests {
    use super::*;
    use pack_sandbox_runner::proposal_receiver::LayMode;

    use core_pack_api::decls::setting::Value as SettingValue;
    use pack_sandbox_runner::{keys, values};
    use proofs_host::{Build, Machine, Vault, models::id};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    pub(in crate::outside) fn build_vault() -> Vault {
        let mut vault = Vault::open(Build::default().with_pack(
            pack_sandbox_runner::declaration(),
            pack_sandbox_runner::body(),
        ));
        vault.install(&pack_sandbox_runner::declaration());
        vault.put_setting(
            keys::WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
            SettingValue::Bool(true),
        );
        vault.put_setting(
            keys::WORKSPACE_RESCUE_RESERVE_BYTES,
            SettingValue::Int(4096),
        );
        vault
    }

    fn sandbox() -> Vault {
        let mut vault = build_vault();
        vault.put_setting(keys::WORKSPACE_HEADROOM_MIN_BYTES, SettingValue::Int(0));
        vault
    }

    pub(in crate::outside) fn open(vault: &mut Vault, disk: &Path) -> WorkspacePool {
        let data = vault.machine.data();
        WorkspacePool::open(vault.host().gate(), &data, disk).unwrap()
    }

    struct Project {
        owner: FolderLease,
        root: Id,
        files: WorkspaceInputs<'static>,
    }

    impl Project {
        fn new(row: &RowKey, root: &str) -> Self {
            Self {
                owner: FolderLease {
                    row: row.clone(),
                    machine: id("machine"),
                    attempt: id("attempt"),
                },
                root: id(root),
                files: [("base".into(), (row.clone(), b"base".as_slice()))].into(),
            }
        }

        fn build(&self, pool: &WorkspacePool) -> Result<Workspace, WorkspaceError> {
            pool.materialize(self.owner.clone(), self.root, id("local"), &self.files)
        }

        fn dirty(&self, pool: &WorkspacePool, slot: Id) {
            assert!(matches!(self.build(pool), Err(WorkspaceError::Dirty(found)) if found==slot));
        }
    }

    fn slot(work: Workspace) -> (Id, PathBuf) {
        (work.metadata().slot_id, work.metadata().root())
    }

    fn metadata(vault: &Path, slot: Id) -> Option<MaterializationLeaseV1> {
        MaterializationLeaseV1::metadata(vault, slot).unwrap()
    }

    fn interrupt_retirement(vault: &Path, slot: Id) -> PathBuf {
        let lock = WorkspaceJournal::acquire(vault, slot).unwrap();
        let mut lease = lock.read().unwrap().unwrap();
        lease.state = WorkspaceState::Retired;
        lock.publish(&lease).unwrap();
        lock.reservoir()
    }

    fn pinned(events: &[Pressure], slot: Id) {
        assert!(
            events
                .iter()
                .any(|p| matches!(p, Pressure::Pinned(id, why) if *id == slot && !why.is_empty())),
            "{events:?}"
        );
    }

    fn rescued(events: &[Pressure], slot: Id) -> BlobHash {
        events
            .iter()
            .find_map(|p| match p {
                Pressure::RescueAck(id, digest) if *id == slot => Some(*digest),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing rescue for {slot:?}: {events:?}"))
    }

    fn policy() -> WorkspacePolicy {
        let declaration = pack_sandbox_runner::declaration();
        let mut policy = WorkspacePolicy::read(|key| {
            declaration
                .keys
                .iter()
                .find(|k| k.name == *key)
                .map(|k| k.default.clone())
        })
        .unwrap();
        policy.headroom_min_bytes = 0;
        policy.rescue_reserve_bytes = 4096;
        policy.allow_degraded_placement = true;
        policy
    }

    #[test]
    fn p29_delta_lay_same_len_edit_mtime_rollback_and_crash_replay() {
        let vault = Machine::new();
        let disk = Machine::new();
        let id = Id::of(START_ON_VOLUME, &[b"root"]);
        let row = RowKey::by_id(Name::new("test.source"), id);

        let mut policy = policy();
        let base: WorkspaceInputs<'_> = [
            ("old".into(), (row.clone(), b"gone".as_slice())),
            ("lib/a".into(), (row.clone(), b"one".as_slice())),
            ("lib/b".into(), (row.clone(), b"keep".as_slice())),
            ("untouched".into(), (row.clone(), b"hold".as_slice())),
        ]
        .into();
        let mut next = base.clone();
        next.remove("old");
        next.insert("lib/a".into(), (row.clone(), b"two"));
        for (attempt, mode) in [
            LayMode::ReflinkElseDelta,
            LayMode::Overlay,
            LayMode::StreamCopy,
        ]
        .into_iter()
        .enumerate()
        {
            policy.lay_mode = mode;
            let pool = WorkspacePool::placed(policy, vault.folder(), disk.folder()).unwrap();
            let who = FolderLease {
                row: row.clone(),
                machine: id,
                attempt: Id::of(START_ON_VOLUME, &[&[attempt as u8]]),
            };
            let mut a = pool
                .checkout(who.clone(), id, id, &base, 2_000_000_000)
                .unwrap();
            let slot = a.lease.root();
            let src = slot.join("run/src");
            let old = a.lease.ledger.clone();
            let untouched = src.join("lib/b").metadata().unwrap();
            assert_eq!(a.report.stats.files_written, 4);
            let completed = 6_000_000_000;
            a.lease.prior_build_completion_ns = completed;
            a.lock.publish(&a.lease).unwrap();
            let crash = mode == LayMode::StreamCopy;
            if crash {
                let target = Inventory::scan(&slot)
                    .unwrap()
                    .target(&next, completed)
                    .unwrap();
                stage(&a.lock, &mut a.lease, target, &next).unwrap();
                // Process dies after removing one path, before installing the replacement.
                fs::remove_file(src.join("old")).unwrap();
                fs::write(src.join("orphan"), b"uncommitted lay").unwrap();
            }
            drop(a);
            let b = pool.checkout(who, id, id, &next, 1_000_000_000).unwrap();
            assert_eq!(
                matches!(b.report.provenance, CacheProvenance::Replayed(_)),
                crash
            );
            assert_eq!(b.report.stats.files_written, 1);
            assert_eq!(b.report.stats.files_preserved, 2);
            assert_eq!(b.report.stats.files_removed, 1);
            assert_eq!(b.lease.ledger.len(), next.len());
            assert!(Inventory::scan(&slot).unwrap().matches(&b.lease.ledger));
            for (path, (_, bytes)) in &next {
                assert_eq!(fs::read(src.join(path)).unwrap(), *bytes);
            }
            for path in ["untouched", "lib/b"] {
                assert_eq!(b.lease.ledger[path], old[path]);
            }
            let after = src.join("lib/b").metadata().unwrap();
            assert_eq!(after.ino(), untouched.ino());
            assert_eq!(after.modified().unwrap(), untouched.modified().unwrap());
            let edited = &b.lease.ledger["lib/a"];
            assert_ne!(edited.hash, old["lib/a"].hash);
            assert!(edited.mtime_ns >= completed);
            let seed = slot.join("seed").join(edited.hash.to_hex());
            assert!(seed.metadata().unwrap().permissions().readonly());
            fs::write(src.join("lib/a"), b"bad").unwrap();
            assert_eq!(fs::read(seed).unwrap(), b"two");
        }
    }

    #[test]
    fn p29_enospc_rescue_reservoir_and_failed_rescue_pins_dirty() {
        let mut vault = sandbox();
        let disk = Machine::new();
        let pool = open(&mut vault, disk.folder());
        let row = vault.keep_record("source", Place::whole_world(id("world")));
        let mut project = Project::new(&row, "source");
        project.files.insert("gone".into(), (row, b"source"));
        let clean = pool
            .materialize(
                project.owner.clone(),
                project.root,
                id("foreign"),
                &project.files,
            )
            .unwrap();
        let (finished, layer) = slot(clean);
        fs::write(layer.join("run/target/object"), b"cache").unwrap();
        let mut work = project.build(&pool).unwrap();
        let src = work.start_build().unwrap().join("src");
        fs::write(src.join("base"), b"now").unwrap();
        fs::write(src.join("created"), [0, 255, 7]).unwrap();
        fs::remove_file(src.join("gone")).unwrap();
        work.checkpoint().unwrap();
        assert_eq!(work.metadata().state, WorkspaceState::Dirty);
        let (dirty, root) = slot(work);
        assert_ne!(dirty, finished);
        let events = pool.build_full().unwrap();
        let digest = rescued(&events, dirty);
        assert_eq!(
            events,
            [
                Pressure::Enospc,
                Pressure::CleanReclaimed(finished),
                Pressure::RescueAck(dirty, digest)
            ]
        );
        assert!(!layer.exists() && !root.exists());
        let expected: DirtyDelta = [
            ("gone".into(), None),
            ("base".into(), Some(b"now".to_vec())),
            ("created".into(), Some(vec![0, 255, 7])),
        ]
        .into();
        assert_eq!(pool.restore(dirty).unwrap(), expected);
        pool.restored(dirty, digest).unwrap();

        let mut full = project.build(&pool).unwrap();
        let path = full.start_build().unwrap().join("src/base");
        let huge = vec![42; 4097];
        fs::write(&path, &huge).unwrap();
        full.checkpoint().unwrap();
        drop(full);
        let events = pool.build_full().unwrap();
        assert!(matches!(
            events.as_slice(),
            [Pressure::Enospc, Pressure::Pinned(_, _)]
        ));
        pinned(&events, dirty);
        assert_eq!(fs::read(&path).unwrap(), huge);
        vault.put_setting(
            keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
            SettingValue::Bool(true),
        );
        let events = open(&mut vault, disk.folder()).build_full().unwrap();
        assert!(matches!(&events[1], Pressure::EvictedWithoutRescue(found, _) if *found == dirty));
        assert!(!path.exists());
        fs::write(vault.machine.data().join("journal-still-writable"), b"ok").unwrap();
    }

    #[test]
    fn p29_acknowledged_rescue_survives_a_smaller_reserve_and_source_retirement() {
        // A child forked by another test can keep the slot locked past drop(work),
        // making build_full skip the slot as active. Run the whole sequence alone.
        let name = "p29_acknowledged_rescue_survives_a_smaller_reserve_and_source_retirement";
        proofs_host::program::in_a_home_of_its_own(module_path!(), name, |_| {
            let mut vault = Vault::open(Build::default());
            let vault_dir = vault.machine.data();
            let disk = Machine::new();
            let mut policy = policy();
            let pool = WorkspacePool::placed(policy, &vault_dir, disk.folder()).unwrap();

            let home = Place::whole_world(id("world"));
            let old = vault.keep_record("old", home);
            let mut project = Project::new(&vault.keep_record("base", home), "rescue");
            project.files.insert("old".into(), (old.clone(), b"old"));
            let mut work = project.build(&pool).unwrap();
            let slot = work.metadata().slot_id;
            let reservoir = work.lock.reservoir();
            let src = work.start_build().unwrap().join("src");
            fs::write(src.join("old"), b"old edit").unwrap();
            fs::write(src.join("new"), b"new edit").unwrap();
            fs::remove_file(src.join("base")).unwrap();
            work.checkpoint().unwrap();
            drop(work);

            let events = pool.build_full().unwrap();

            let original = rescued(&events, slot);
            assert_eq!(
                events,
                [Pressure::Enospc, Pressure::RescueAck(slot, original)]
            );
            assert!(!src.exists());
            assert_eq!(
                pool.restore(slot).unwrap()["old"].as_deref(),
                Some(b"old edit".as_slice())
            );
            vault.erase(&old, home);
            let expected: DirtyDelta = [
                ("base".into(), None),
                ("new".into(), Some(b"new edit".to_vec())),
            ]
            .into();
            assert_eq!(pool.restore(slot).unwrap(), expected);

            policy.rescue_reserve_bytes = 1;
            let mut next = WorkspacePool::placed(policy, &vault_dir, disk.folder()).unwrap();
            let blocked = reservoir.with_extension("next");
            fs::create_dir(&blocked).unwrap();
            for evict in [false, true] {
                next.policy.evict_on_failed_rescue = evict;
                let events = next.settle().unwrap();

                assert_eq!(events.len(), 1);
                pinned(&events, slot);
                assert_eq!(
                    metadata(&vault_dir, slot).unwrap().state,
                    WorkspaceState::Rescued(original)
                );
                assert_eq!(next.restore(slot).unwrap(), expected);
            }
            fs::remove_dir(blocked).unwrap();
            let events = next.settle().unwrap();
            assert_eq!(events.len(), 1);
            let digest = rescued(&events, slot);
            assert_ne!(digest, original);
            assert_eq!(next.restore(slot).unwrap(), expected);
            assert!(next.settle().unwrap().is_empty());
            next.restored(slot, digest).unwrap();
        });
    }

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn read_only(run: &Path, name: &str, link: Option<&Path>) {
        let path = run.join(name).join("ro");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("edit"), b"keep-me").unwrap();
        if let Some(link) = link {
            symlink(link, path.join("outside")).unwrap();
        }
        mode(&path, 0o555);
    }

    #[test]
    fn p29_readonly_guest_dir_is_removed_by_erase_rescue_and_retire() {
        let mut vault = sandbox();
        let disk = Machine::new();
        let outside = Machine::new();
        let file = outside.folder().join("file");
        let dir = outside.folder().join("dir");
        fs::write(&file, b"untouched").unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("precious"), b"safe").unwrap();
        mode(&file, 0o400);
        mode(&dir, 0o555);
        let pool = open(&mut vault, disk.folder());
        let home = Place::whole_world(id("world"));
        let row = vault.keep_record("base", home);
        let interrupted = Project::new(&row, "interrupted");
        let mut work = interrupted.build(&pool).unwrap();
        let run = work.start_build().unwrap();
        read_only(&run, "target", Some(&file));
        mode(&run.join("target"), 0o555);
        drop(work);
        let (clean, clean_root) = {
            let restarted = interrupted.build(&pool).unwrap();
            assert_eq!(restarted.report().provenance, CacheProvenance::Invalidated);
            assert!(!run.join("target/ro").exists());
            read_only(&run, "home", Some(&file));
            read_only(&run, "target", Some(&dir));
            slot(restarted)
        };
        let mut work = Project::new(&row, "dirty").build(&pool).unwrap();
        let run = work.start_build().unwrap();
        read_only(&run, "src", None);
        read_only(&run, "home", None);
        work.checkpoint().unwrap();
        assert_eq!(work.metadata().state, WorkspaceState::Dirty);
        let (dirty, dirty_root) = slot(work);
        let events = pool.build_full().unwrap();
        assert!(events.contains(&Pressure::CleanReclaimed(clean)));
        let digest = rescued(&events, dirty);
        assert!(!clean_root.exists() && !dirty_root.exists());
        assert_eq!(
            pool.restore(dirty).unwrap()["ro/edit"].as_deref(),
            Some(b"keep-me".as_slice())
        );
        pool.restored(dirty, digest).unwrap();

        let secret = vault.keep_record("secret", home);
        let work = Project::new(&secret, "erase").build(&pool).unwrap();
        let run = work.metadata().root().join("run");
        read_only(&run, "src", None);
        read_only(&run, "home", Some(&file));
        read_only(&run, "target", Some(&dir));
        let (erased, path) = slot(work);
        vault.erase(&secret, home);
        vault.close();
        let (_store, writer) = vault.machine.closed_store_with_writer();
        let data = vault.machine.data();
        assert!(writer.folder_copies_of(&secret).unwrap().is_empty());
        assert!(!data.join("folders/erase-debt").exists());
        assert!(!path.exists());
        assert_eq!(metadata(&data, erased), None);
        for (target, expected) in [(&file, 0o400), (&dir, 0o555)] {
            assert_eq!(target.metadata().unwrap().mode() & 0o777, expected);
        }
        assert_eq!(fs::read(&file).unwrap(), b"untouched");
        assert_eq!(fs::read(dir.join("precious")).unwrap(), b"safe");
        mode(&dir, 0o700);
    }

    #[test]
    fn p29_guest_symlink_in_src_isolates_slot_keeps_receipt_and_pool_open() {
        let mut vault = sandbox();
        let disk = Machine::new();
        let outside = Machine::new();
        let file = outside.folder().join("untouched");
        fs::write(&file, b"do-not-follow").unwrap();
        let data = vault.machine.data();
        let home = Place::whole_world(id("world"));
        let pool = open(&mut vault, disk.folder());
        let damaged = ["symlink", "hardlink"].map(|kind| {
            let project = Project::new(&vault.keep_record(kind, home), kind);
            let mut work = project.build(&pool).unwrap();
            let src = work.start_build().unwrap().join("src");
            let link = src.join("alias");
            if kind == "symlink" {
                symlink(&file, link).unwrap();
            } else {
                fs::hard_link(src.join("base"), link).unwrap();
            }
            work.checkpoint().unwrap();
            assert_eq!(work.metadata().state, WorkspaceState::Dirty);
            pinned(&work.report().pressure, work.metadata().slot_id);
            let (id, path) = slot(work);
            (project, id, path)
        });
        let normal = Project::new(&vault.keep_record("clean", home), "clean");
        drop(normal.build(&pool).unwrap());
        for (project, _, _) in &damaged {
            vault.erase(&project.owner.row, home);
        }
        let reopened = open(&mut vault, disk.folder());
        let mut live = normal.build(&reopened).unwrap();
        live.start_build().unwrap();
        live.checkpoint().unwrap();
        assert_eq!(live.metadata().state, WorkspaceState::Clean);
        drop(live);
        for (project, id, _) in &damaged {
            pinned(reopened.startup_pressure(), *id);
            project.dirty(&reopened, *id);
            assert!(metadata(&data, *id).is_some());
        }
        assert!(data.join("folders/erase-debt").exists());
        vault.put_setting(
            keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
            SettingValue::Bool(true),
        );
        let evict = open(&mut vault, disk.folder());
        for (_, id, path) in &damaged {
            let events = evict.startup_pressure();
            assert!(
                events
                    .iter()
                    .any(|p| matches!(p, Pressure::EvictedWithoutRescue(found, _) if found == id))
            );
            assert!(!path.exists());
            assert_eq!(metadata(&data, *id), None);
        }
        vault.reopen();
        vault.close();
        let (_store, writer) = vault.machine.closed_store_with_writer();
        for (project, _, _) in damaged {
            assert!(
                writer
                    .folder_copies_of(&project.owner.row)
                    .unwrap()
                    .is_empty()
            );
        }
        assert!(!data.join("folders/erase-debt").exists());
        assert_eq!(fs::read(&file).unwrap(), b"do-not-follow");
    }

    #[test]
    fn p29_volume_identity_survives_remount_rejects_swap_and_handles_placement_change() {
        let disk = Machine::new();
        let probe = Machine::new();
        let mount = disk.folder().join("mount");
        let remount = disk.folder().join("remount");
        let saved = disk.folder().join("saved");
        let gone = disk.folder().join("gone");
        let marker = mount.join(".oneiron-volume-id");
        fs::create_dir(&mount).unwrap();
        let placed = VolumePlacement::probe(probe.folder(), &mount).unwrap();
        fs::create_dir(&remount).unwrap();
        fs::copy(&marker, remount.join(".oneiron-volume-id")).unwrap();
        assert_ne!(
            mount.metadata().unwrap().ino(),
            remount.metadata().unwrap().ino()
        );
        fs::rename(&mount, &saved).unwrap();
        fs::rename(&remount, &mount).unwrap();
        placed.verify(probe.folder()).unwrap();
        let changed = || {
            let err = placed.verify(probe.folder()).unwrap_err();
            assert!(
                err.to_string().contains("workspace volume changed"),
                "{err}"
            );
        };
        fs::rename(&mount, &gone).unwrap();
        changed();
        fs::create_dir(&mount).unwrap();
        changed();
        assert!(!marker.exists());
        let other = VolumePlacement::probe(Machine::new().folder(), &mount).unwrap();
        assert_ne!(other.build_volume, placed.build_volume);
        changed();
        fs::remove_dir_all(&mount).unwrap();
        fs::rename(&saved, &mount).unwrap();
        placed.verify(probe.folder()).unwrap();

        let mut vault = sandbox();
        let build = disk.folder().join("build");
        fs::create_dir(&build).unwrap();
        let data = vault.machine.data();
        let home = Place::whole_world(id("world"));
        let kept = vault.keep_record("base", home);
        let revoked = vault.keep_record("revoked", home);
        let project = Project::new(&kept, "main");
        let mut mixed = Project::new(&kept, "mixed");
        mixed
            .files
            .insert("secret".into(), (revoked.clone(), b"erase-me"));
        let pool = open(&mut vault, &build);
        let (clean, clean_path) = slot(project.build(&pool).unwrap());
        let (retired, retired_path) = slot(Project::new(&kept, "retired").build(&pool).unwrap());
        let mut work = mixed.build(&pool).unwrap();
        fs::write(work.start_build().unwrap().join("src/base"), b"edited").unwrap();
        work.checkpoint().unwrap();
        let (dirty, dirty_path) = slot(work);
        vault.erase(&revoked, home);
        let place = |vault: &mut Vault, where_: &str| {
            let name = SettingValue::Name(Name::parse(where_).unwrap());
            vault.put_setting(keys::WORKSPACE_PLACEMENT, name);
        };
        place(&mut vault, values::VAULT_BESIDE_STORE);
        interrupt_retirement(&data, retired);
        let beside = open(&mut vault, &build);
        let events = beside.startup_pressure();
        assert!(events.contains(&Pressure::CleanReclaimed(retired)));
        assert_eq!(metadata(&data, retired), None);
        let digest = rescued(events, dirty);
        assert!(!retired_path.exists() && !dirty_path.exists());
        let restored = beside.restore(dirty).unwrap();
        assert_eq!(restored["base"].as_deref(), Some(b"edited".as_slice()));
        assert!(!restored.contains_key("secret"));
        beside.restored(dirty, digest).unwrap();
        assert_ne!(slot(project.build(&beside).unwrap()).0, clean);
        assert!(
            beside
                .build_full()
                .unwrap()
                .contains(&Pressure::CleanReclaimed(clean))
        );
        assert!(!clean_path.exists());

        place(&mut vault, values::SPLIT_BUILD_VOLUME);
        let split = open(&mut vault, &build);
        let (back, _) = slot(project.build(&split).unwrap());
        place(&mut vault, values::VAULT_BESIDE_STORE);
        interrupt_retirement(&data, back);
        let offline = disk.folder().join("offline");
        fs::rename(&build, &offline).unwrap();
        let beside = open(&mut vault, &build);
        pinned(beside.startup_pressure(), back);
        assert!(metadata(&data, back).is_some());
        fs::rename(&offline, &build).unwrap();
        assert_eq!(beside.settle().unwrap(), [Pressure::CleanReclaimed(back)]);
        assert_eq!(metadata(&data, back), None);
    }

    #[test]
    fn p29_interrupted_retire_finishes_on_store_open_without_folders_dir_and_on_pool_settle() {
        use core_secret::FileKey;

        use core_store::Store;
        use std::sync::Arc;
        for on_open in [true, false] {
            let vault = Machine::new();
            let data = vault.folder();
            let key = Arc::new(FileKey::generate());
            let reopen = || Store::open(data, key.clone(), "p29-retire").unwrap();
            if on_open {
                drop(reopen());
            }
            let disk = Machine::new();
            let pool = WorkspacePool::placed(policy(), data, disk.folder()).unwrap();
            let row = RowKey::by_id(Name::new("test.source"), id("row"));
            let project = Project::new(&row, "retire");
            let (slot, root) = slot(project.build(&pool).unwrap());
            let rescue = interrupt_retirement(data, slot);
            let reserve = rescue.with_extension("reserve");
            fs::write(&rescue, b"stale-rescue").unwrap();
            let paths = [root, rescue, reserve];
            assert!(paths.iter().all(|path| path.exists()));
            assert!(!data.join("folders").exists());
            if on_open {
                drop(reopen());
            } else {
                project.dirty(&pool, slot);
                assert_eq!(pool.settle().unwrap(), [Pressure::CleanReclaimed(slot)]);
            }
            assert!(paths.iter().all(|path| !path.exists()));
            assert_eq!(metadata(data, slot), None);
            assert!(!data.join("folders").exists());
            let reused = project.build(&pool).unwrap();
            assert_eq!(reused.metadata().slot_id, slot);
            assert_eq!(reused.report().provenance, CacheProvenance::Cold);
        }
    }
}
