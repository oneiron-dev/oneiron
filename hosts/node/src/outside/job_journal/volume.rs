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
mod workspace_tests {
    use super::*;
    use pack_sandbox_runner::proposal_receiver::LayMode;
    use proofs_host::Machine;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn p29_delta_lay_same_len_edit_mtime_rollback_and_crash_replay() {
        let vault = Machine::new();
        let disk = Machine::new();
        let id = Id::of(START_ON_VOLUME, &[b"root"]);
        let row = RowKey::by_id(Name::new("test.source"), id);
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
        let vault = Machine::new();
        let disk = Machine::new();
        let domain = Id::of(START_ON_VOLUME, &[b"local"]);
        let other = Id::of(START_ON_VOLUME, &[b"foreign"]);
        let row = RowKey::by_id(Name::new("test.source"), domain);
        let who = FolderLease {
            row: row.clone(),
            machine: domain,
            attempt: domain,
        };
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
        let pool = WorkspacePool::placed(policy, vault.folder(), disk.folder()).unwrap();
        let files: WorkspaceInputs<'_> = [
            ("gone".into(), (row.clone(), b"source".as_slice())),
            ("edit".into(), (row, b"was".as_slice())),
        ]
        .into();
        let clean = pool
            .materialize(who.clone(), domain, other, &files)
            .unwrap();
        let finished = clean.lease.slot_id;
        let layer = clean.lease.root();
        fs::write(layer.join("run/target/object"), b"cache").unwrap();
        drop(clean);
        let mut work = pool
            .materialize(who.clone(), domain, domain, &files)
            .unwrap();
        let slot = work.lease.slot_id;
        assert_ne!(finished, slot);
        let root = work.lease.root();
        let src = work.start_build().unwrap().join("src");
        fs::write(src.join("edit"), b"now").unwrap();
        fs::write(src.join("created"), [0, 255, 7]).unwrap();
        fs::remove_file(src.join("gone")).unwrap();
        work.checkpoint().unwrap();
        assert_eq!(work.lease.state, WorkspaceState::Dirty);
        drop(work);
        let events = pool.reclaim(Pressure::Enospc).unwrap();
        assert_eq!(events[1], Pressure::CleanReclaimed(finished));
        let Pressure::RescueAck(saved, digest) = events[2] else {
            panic!("{events:?}")
        };
        assert_eq!(saved, slot);
        assert!(!layer.exists() && !root.exists());
        let expected: DirtyDelta = [
            ("gone".into(), None),
            ("edit".into(), Some(b"now".to_vec())),
            ("created".into(), Some(vec![0, 255, 7])),
        ]
        .into();
        assert_eq!(pool.restore(slot).unwrap(), expected);
        pool.restored(slot, digest).unwrap();
        let mut full = pool.materialize(who, domain, domain, &files).unwrap();
        let path = full.start_build().unwrap().join("src/edit");
        let huge = vec![42; policy.rescue_reserve_bytes as usize + 1];
        fs::write(&path, &huge).unwrap();
        full.checkpoint().unwrap();
        drop(full);
        let events = pool.reclaim(Pressure::Enospc).unwrap();
        assert!(
            matches!(&events[..],[Pressure::Enospc,Pressure::Pinned(id,reason)] if *id==slot && !reason.is_empty())
        );
        assert_eq!(fs::read(&path).unwrap(), huge);
        policy.evict_on_failed_rescue = true;
        let authorized = WorkspacePool::placed(policy, vault.folder(), disk.folder()).unwrap();
        let evidence = authorized.build_full().unwrap();
        assert!(matches!(&evidence[1], Pressure::EvictedWithoutRescue(id, _) if *id == slot));
        assert!(!path.exists());
        fs::write(vault.folder().join("journal-still-writable"), b"ok").unwrap();
    }

    fn p29_test_policy() -> WorkspacePolicy {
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

    fn p29_vault_with_sandbox() -> proofs_host::Vault {
        use core_pack_api::decls::setting::Value as SettingValue;
        use pack_sandbox_runner::keys;

        let mut vault = proofs_host::Vault::open(proofs_host::Build::default().with_pack(
            pack_sandbox_runner::declaration(),
            pack_sandbox_runner::body(),
        ));
        vault.install(&pack_sandbox_runner::declaration());
        vault.put_setting(
            keys::WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
            SettingValue::Bool(true),
        );
        vault.put_setting(keys::WORKSPACE_HEADROOM_MIN_BYTES, SettingValue::Int(0));
        vault.put_setting(
            keys::WORKSPACE_RESCUE_RESERVE_BYTES,
            SettingValue::Int(4096),
        );
        vault
    }

    #[test]
    fn p29_acknowledged_rescue_survives_a_smaller_reserve_and_source_retirement() {
        // A child forked by another test can keep the slot locked past drop(work),
        // making build_full skip the slot as active. Run the whole sequence alone.
        let name = "p29_acknowledged_rescue_survives_a_smaller_reserve_and_source_retirement";
        proofs_host::program::in_a_home_of_its_own(module_path!(), name, |_| {
            let mut vault = proofs_host::Vault::open(proofs_host::Build::default());
            let vault_dir = vault.machine.data();
            let disk = Machine::new();
            let mut policy = p29_test_policy();
            let pool = WorkspacePool::placed(policy, &vault_dir, disk.folder()).unwrap();
            let id = Id::of(START_ON_VOLUME, &[b"rescue"]);
            let home = Place::whole_world(id);
            let old = vault.keep_record("old", home);
            let keep = vault.keep_record("keep", home);
            let who = FolderLease {
                row: keep.clone(),
                machine: id,
                attempt: id,
            };
            let inputs: WorkspaceInputs<'_> = [
                ("old".into(), (old.clone(), b"old".as_slice())),
                ("keep".into(), (keep, b"keep".as_slice())),
            ]
            .into();
            let mut work = pool.materialize(who, id, id, &inputs).unwrap();
            let slot = work.lease.slot_id;
            let reservoir = work.lock.reservoir();
            let src = work.start_build().unwrap().join("src");
            fs::write(src.join("old"), b"old edit").unwrap();
            fs::write(src.join("new"), b"new edit").unwrap();
            fs::remove_file(src.join("keep")).unwrap();
            work.checkpoint().unwrap();
            drop(work);

            let events = pool.build_full().unwrap();
            let [Pressure::Enospc, Pressure::RescueAck(saved, original)] = events.as_slice() else {
                panic!("{events:?}")
            };
            assert_eq!(*saved, slot);
            assert!(!src.exists());
            assert_eq!(
                pool.restore(slot).unwrap()["old"].as_deref(),
                Some(b"old edit".as_slice())
            );
            vault.erase(&old, home);
            let expected: DirtyDelta = [
                ("keep".into(), None),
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
                assert!(matches!(
                    events.as_slice(),
                    [Pressure::Pinned(id, reason)] if *id == slot && !reason.is_empty()
                ));
                let lease = MaterializationLeaseV1::metadata(&vault_dir, slot)
                    .unwrap()
                    .unwrap();
                assert_eq!(lease.state, WorkspaceState::Rescued(*original));
                assert_eq!(next.restore(slot).unwrap(), expected);
            }

            fs::remove_dir(blocked).unwrap();
            let events = next.settle().unwrap();
            let [Pressure::RescueAck(saved, digest)] = events.as_slice() else {
                panic!("{events:?}")
            };
            assert_eq!(*saved, slot);
            assert_ne!(digest, original);
            assert_eq!(next.restore(slot).unwrap(), expected);
            assert!(next.settle().unwrap().is_empty());
            next.restored(slot, *digest).unwrap();
        });
    }

    #[test]
    fn p29_readonly_guest_dir_is_removed_by_erase_rescue_and_retire() {
        use core_rows::scope::Moment;
        use core_secret::FileKey;
        use core_store::{Batch, Change, Draft, Op, Stamp, Store};
        use std::os::unix::fs::{PermissionsExt, symlink};
        use std::sync::Arc;

        let vault = Machine::new();
        let disk = Machine::new();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("outside-file");
        fs::write(&outside_file, b"untouched-file").unwrap();
        fs::set_permissions(&outside_file, fs::Permissions::from_mode(0o400)).unwrap();
        let outside_dir = outside.path().join("outside-dir");
        fs::create_dir(&outside_dir).unwrap();
        fs::write(outside_dir.join("precious"), b"untouched-dir").unwrap();
        fs::set_permissions(&outside_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let policy = p29_test_policy();
        let pool = WorkspacePool::placed(policy, vault.folder(), disk.folder()).unwrap();
        let id = Id::of(START_ON_VOLUME, &[b"ro-root"]);
        let row = RowKey::by_id(Name::new("test.source"), id);
        let files: WorkspaceInputs<'_> =
            [("base".into(), (row.clone(), b"base".as_slice()))].into();

        // 1. Checkout invalidates run/target even when guest left 0555 directories + symlink inside.
        let who_inv = FolderLease {
            row: row.clone(),
            machine: id,
            attempt: Id::of(START_ON_VOLUME, &[b"inv"]),
        };
        let mut ws_inv = pool.materialize(who_inv.clone(), id, id, &files).unwrap();
        let inv_target = ws_inv.start_build().unwrap().join("target");
        fs::create_dir_all(inv_target.join("ro_sub")).unwrap();
        fs::write(inv_target.join("ro_sub/obj"), b"stale").unwrap();
        symlink(&outside_file, inv_target.join("ro_sub/out")).unwrap();
        fs::set_permissions(inv_target.join("ro_sub"), fs::Permissions::from_mode(0o555)).unwrap();
        fs::set_permissions(&inv_target, fs::Permissions::from_mode(0o555)).unwrap();
        // Drop without checkpoint so lease stays Running with clean run/src -> next checkout invalidates target.
        drop(ws_inv);
        let ws_inv2 = pool.materialize(who_inv, id, id, &files).unwrap();
        assert_eq!(ws_inv2.report.provenance, CacheProvenance::Invalidated);
        assert!(!inv_target.join("ro_sub").exists());
        drop(ws_inv2);

        // 2. reclaim_one retires clean slot and rescues dirty slot containing 0555 dirs under src/home/target.
        let who_clean = FolderLease {
            row: row.clone(),
            machine: id,
            attempt: Id::of(START_ON_VOLUME, &[b"clean-ro"]),
        };
        let ws_clean = pool.materialize(who_clean, id, id, &files).unwrap();
        let clean_id = ws_clean.lease.slot_id;
        let clean_root = ws_clean.lease.root();
        for sub in ["run/home/ro_home", "run/target/ro_target"] {
            fs::create_dir_all(clean_root.join(sub)).unwrap();
            fs::write(clean_root.join(sub).join("f"), b"x").unwrap();
        }
        symlink(&outside_file, clean_root.join("run/home/ro_home/link_f")).unwrap();
        symlink(&outside_dir, clean_root.join("run/target/ro_target/link_d")).unwrap();
        for sub in ["run/home/ro_home", "run/target/ro_target"] {
            fs::set_permissions(clean_root.join(sub), fs::Permissions::from_mode(0o555)).unwrap();
        }
        drop(ws_clean);

        let who_dirty = FolderLease {
            row: row.clone(),
            machine: id,
            attempt: Id::of(START_ON_VOLUME, &[b"dirty-ro"]),
        };
        let mut ws_dirty = pool.materialize(who_dirty, id, id, &files).unwrap();
        let dirty_id = ws_dirty.lease.slot_id;
        let dirty_root = ws_dirty.lease.root();
        let run_dir = ws_dirty.start_build().unwrap();
        fs::create_dir_all(run_dir.join("src/ro_src")).unwrap();
        fs::write(run_dir.join("src/ro_src/edit"), b"keep-me").unwrap();
        fs::set_permissions(
            run_dir.join("src/ro_src"),
            fs::Permissions::from_mode(0o555),
        )
        .unwrap();
        fs::create_dir_all(run_dir.join("home/ro_home")).unwrap();
        fs::write(run_dir.join("home/ro_home/cfg"), b"tmp").unwrap();
        fs::set_permissions(
            run_dir.join("home/ro_home"),
            fs::Permissions::from_mode(0o555),
        )
        .unwrap();
        ws_dirty.checkpoint().unwrap();
        assert_eq!(ws_dirty.lease.state, WorkspaceState::Dirty);
        drop(ws_dirty);

        let events = pool.reclaim(Pressure::Enospc).unwrap();
        assert!(events.contains(&Pressure::CleanReclaimed(clean_id)));
        assert!(!clean_root.exists());
        let digest = events
            .iter()
            .find_map(|ev| match ev {
                Pressure::RescueAck(slot, hash) if *slot == dirty_id => Some(*hash),
                _ => None,
            })
            .expect("dirty slot rescued despite 0555 directories");
        assert!(!dirty_root.exists());
        assert_eq!(
            pool.restore(dirty_id).unwrap().get("ro_src/edit"),
            Some(&Some(b"keep-me".to_vec()))
        );
        pool.restored(dirty_id, digest).unwrap();

        // 3. Erase settlement (Store::open -> settle_workspaces) removes 0555 trees and clears debt.
        let erase_vault = Machine::new();
        let erase_disk = Machine::new();
        let fk = Arc::new(FileKey::generate());
        let erased_row = RowKey::by_id(
            Name::new("test.source"),
            Id::of(START_ON_VOLUME, &[b"erased"]),
        );
        let place = Place::whole_world(Id::of(START_ON_VOLUME, &[b"world"]));
        let stamp = Stamp {
            who: id,
            when: Moment(1),
            basis: id,
            machine: id,
        };
        let erase_root;
        let erase_slot_id;
        {
            let (_store, mut w) = Store::open(erase_vault.folder(), fk.clone(), "p29-ro").unwrap();
            let draft = Draft::of(
                erased_row.clone(),
                Name::new("test.kind"),
                place,
                &"secret".to_string(),
            );
            w.apply(Change::from_batch(Batch::new().put(draft), &stamp))
                .unwrap();

            let erase_pool =
                WorkspacePool::placed(policy, erase_vault.folder(), erase_disk.folder()).unwrap();
            let erase_files: WorkspaceInputs<'_> = [(
                "secret.txt".into(),
                (erased_row.clone(), b"secret".as_slice()),
            )]
            .into();
            let who_erase = FolderLease {
                row: erased_row.clone(),
                machine: id,
                attempt: Id::of(START_ON_VOLUME, &[b"erase-ro"]),
            };
            let ws_erase = erase_pool
                .materialize(who_erase, id, id, &erase_files)
                .unwrap();
            erase_slot_id = ws_erase.lease.slot_id;
            erase_root = ws_erase.lease.root();
            for sub in ["run/src/ro_src", "run/home/ro_home", "run/target/ro_target"] {
                fs::create_dir_all(erase_root.join(sub)).unwrap();
                fs::write(erase_root.join(sub).join("f"), b"secret").unwrap();
            }
            symlink(&outside_file, erase_root.join("run/home/ro_home/sym_f")).unwrap();
            symlink(&outside_dir, erase_root.join("run/target/ro_target/sym_d")).unwrap();
            for sub in ["run/src/ro_src", "run/home/ro_home", "run/target/ro_target"] {
                fs::set_permissions(erase_root.join(sub), fs::Permissions::from_mode(0o555))
                    .unwrap();
            }
            drop(ws_erase);

            w.apply(Change {
                expects: vec![],
                ops: vec![Op::Delete {
                    key: erased_row.clone(),
                }],
            })
            .unwrap();
        }
        let (_store, w) = Store::open(erase_vault.folder(), fk, "p29-ro").unwrap();
        assert!(w.folder_copies_of(&erased_row).unwrap().is_empty());
        assert!(!erase_vault.folder().join("folders/erase-debt").exists());
        assert!(!erase_root.exists());
        assert_eq!(
            MaterializationLeaseV1::metadata(erase_vault.folder(), erase_slot_id).unwrap(),
            None
        );

        // Outside symlink targets were never followed or chmodded.
        assert_eq!(fs::read(&outside_file).unwrap(), b"untouched-file");
        assert_eq!(
            fs::metadata(&outside_file).unwrap().permissions().mode() & 0o777,
            0o400
        );
        assert_eq!(
            fs::metadata(&outside_dir).unwrap().permissions().mode() & 0o777,
            0o555
        );
        assert_eq!(
            fs::read(outside_dir.join("precious")).unwrap(),
            b"untouched-dir"
        );
        fs::set_permissions(&outside_dir, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn p29_guest_symlink_in_src_isolates_slot_keeps_receipt_and_pool_open() {
        use core_pack_api::decls::setting::Value as SettingValue;
        use pack_sandbox_runner::keys;
        use std::os::unix::fs::symlink;

        let mut vault = p29_vault_with_sandbox();
        let disk = Machine::new();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("host-secret");
        fs::write(&outside_file, b"do-not-follow").unwrap();

        let home = Place::whole_world(Id::of(START_ON_VOLUME, &[b"symlink-home"]));
        let row_a = vault.keep_record("slot-a-source", home);
        let row_h = vault.keep_record("slot-h-source", home);
        let row_b = vault.keep_record("slot-b-source", home);
        let vault_dir = vault.machine.data();

        let pool = WorkspacePool::open(vault.host().gate(), &vault_dir, disk.folder()).unwrap();
        let domain = Id::of(START_ON_VOLUME, &[b"domain"]);
        let root_a = Id::of(START_ON_VOLUME, &[b"root-a"]);
        let root_h = Id::of(START_ON_VOLUME, &[b"root-h"]);
        let root_b = Id::of(START_ON_VOLUME, &[b"root-b"]);

        let who_a = FolderLease {
            row: row_a.clone(),
            machine: domain,
            attempt: root_a,
        };
        let who_h = FolderLease {
            row: row_h.clone(),
            machine: domain,
            attempt: root_h,
        };
        let who_b = FolderLease {
            row: row_b.clone(),
            machine: domain,
            attempt: root_b,
        };
        let inputs_a: WorkspaceInputs<'_> =
            [("a.txt".into(), (row_a.clone(), b"alpha".as_slice()))].into();
        let inputs_h: WorkspaceInputs<'_> =
            [("h.txt".into(), (row_h.clone(), b"hotel".as_slice()))].into();
        let inputs_b: WorkspaceInputs<'_> =
            [("b.txt".into(), (row_b.clone(), b"bravo".as_slice()))].into();

        // Guest leaves a symlink in slot A's run/src.
        let mut ws_a = pool
            .materialize(who_a.clone(), root_a, domain, &inputs_a)
            .unwrap();
        let slot_a = ws_a.lease.slot_id;
        let path_a = ws_a.lease.root();
        let src_a = ws_a.start_build().unwrap().join("src");
        symlink(&outside_file, src_a.join("escape")).unwrap();
        ws_a.checkpoint().unwrap();
        assert_eq!(ws_a.metadata().state, WorkspaceState::Dirty);
        assert!(
            ws_a.report()
                .pressure
                .iter()
                .any(|p| matches!(p, Pressure::Pinned(id, _) if *id == slot_a))
        );
        drop(ws_a);

        // Guest leaves a hardlink in slot H's run/src.
        let mut ws_h = pool
            .materialize(who_h.clone(), root_h, domain, &inputs_h)
            .unwrap();
        let slot_h = ws_h.lease.slot_id;
        let path_h = ws_h.lease.root();
        let src_h = ws_h.start_build().unwrap().join("src");
        fs::hard_link(src_h.join("h.txt"), src_h.join("alias.txt")).unwrap();
        ws_h.checkpoint().unwrap();
        assert_eq!(ws_h.metadata().state, WorkspaceState::Dirty);
        assert!(
            ws_h.report()
                .pressure
                .iter()
                .any(|p| matches!(p, Pressure::Pinned(id, _) if *id == slot_h))
        );
        drop(ws_h);

        // Healthy slot B.
        let ws_b = pool
            .materialize(who_b.clone(), root_b, domain, &inputs_b)
            .unwrap();
        drop(ws_b);

        // Erase source rows of slots A and H; reopen pool under default evict_on_failed_rescue=false.
        vault.erase(&row_a, home);
        vault.erase(&row_h, home);
        let pool_default =
            WorkspacePool::open(vault.host().gate(), &vault_dir, disk.folder()).unwrap();
        assert!(
            pool_default
                .startup_pressure()
                .iter()
                .any(|p| matches!(p, Pressure::Pinned(id, _) if *id == slot_a))
        );
        assert!(
            pool_default
                .startup_pressure()
                .iter()
                .any(|p| matches!(p, Pressure::Pinned(id, _) if *id == slot_h))
        );

        // Healthy slot B still checks out and runs normally while A and H refuse checkout as Dirty.
        let mut ws_b2 = pool_default
            .materialize(who_b, root_b, domain, &inputs_b)
            .unwrap();
        let _ = ws_b2.start_build().unwrap();
        ws_b2.checkpoint().unwrap();
        assert_eq!(ws_b2.metadata().state, WorkspaceState::Clean);
        drop(ws_b2);

        assert!(matches!(
            pool_default.materialize(who_a, root_a, domain, &inputs_a),
            Err(WorkspaceError::Dirty(id)) if id == slot_a
        ));
        assert!(matches!(
            pool_default.materialize(who_h, root_h, domain, &inputs_h),
            Err(WorkspaceError::Dirty(id)) if id == slot_h
        ));
        assert!(
            MaterializationLeaseV1::metadata(&vault_dir, slot_a)
                .unwrap()
                .is_some()
        );
        assert!(
            MaterializationLeaseV1::metadata(&vault_dir, slot_h)
                .unwrap()
                .is_some()
        );
        assert!(vault_dir.join("folders/erase-debt").exists());

        // Under authorized evict_on_failed_rescue=true, both bad slots are cleanly evicted and erase debt settles.
        vault.put_setting(
            keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
            SettingValue::Bool(true),
        );
        let pool_evict =
            WorkspacePool::open(vault.host().gate(), &vault_dir, disk.folder()).unwrap();
        assert!(
            pool_evict
                .startup_pressure()
                .iter()
                .any(|p| matches!(p, Pressure::EvictedWithoutRescue(id, _) if *id == slot_a))
        );
        assert!(
            pool_evict
                .startup_pressure()
                .iter()
                .any(|p| matches!(p, Pressure::EvictedWithoutRescue(id, _) if *id == slot_h))
        );
        assert!(!path_a.exists() && !path_h.exists());
        assert_eq!(
            MaterializationLeaseV1::metadata(&vault_dir, slot_a).unwrap(),
            None
        );
        assert_eq!(
            MaterializationLeaseV1::metadata(&vault_dir, slot_h).unwrap(),
            None
        );

        vault.reopen();
        vault.close();
        let (_store, w) = vault.machine.closed_store_with_writer();
        assert!(w.folder_copies_of(&row_a).unwrap().is_empty());
        assert!(w.folder_copies_of(&row_h).unwrap().is_empty());
        assert!(!vault_dir.join("folders/erase-debt").exists());
        assert_eq!(fs::read(&outside_file).unwrap(), b"do-not-follow");
    }

    #[test]
    fn p29_volume_identity_survives_remount_rejects_swap_and_handles_placement_change() {
        use core_pack_api::decls::setting::Value as SettingValue;
        use pack_sandbox_runner::{keys, values};

        // Part A: Marker-based VolumePlacement::verify survives remount (new inode) and fails closed on swap.
        let probe_vault = Machine::new();
        let probe_disk = Machine::new();
        let mount = probe_disk.folder().join("mount");
        fs::create_dir(&mount).unwrap();
        let placed = VolumePlacement::probe(probe_vault.folder(), &mount).unwrap();
        let build_marker = mount.join(".oneiron-volume-id");
        let marker_bytes = fs::read(&build_marker).unwrap();

        let remount = probe_disk.folder().join("remount");
        fs::create_dir(&remount).unwrap();
        fs::write(remount.join(".oneiron-volume-id"), &marker_bytes).unwrap();
        assert_ne!(
            fs::metadata(&mount).unwrap().ino(),
            fs::metadata(&remount).unwrap().ino()
        );
        let saved = probe_disk.folder().join("saved");
        fs::rename(&mount, &saved).unwrap();
        fs::rename(&remount, &mount).unwrap();
        placed.verify(probe_vault.folder()).unwrap();

        // Missing build directory fails closed.
        let gone = probe_disk.folder().join("gone");
        fs::rename(&mount, &gone).unwrap();
        assert!(
            placed
                .verify(probe_vault.folder())
                .unwrap_err()
                .to_string()
                .contains("workspace volume changed")
        );

        // Fresh empty replacement fails closed without creating a marker.
        fs::create_dir(&mount).unwrap();
        assert!(
            placed
                .verify(probe_vault.folder())
                .unwrap_err()
                .to_string()
                .contains("workspace volume changed")
        );
        assert!(!build_marker.exists());

        // Swapped directory carrying a different volume marker fails closed.
        let other_vault = Machine::new();
        let other = VolumePlacement::probe(other_vault.folder(), &mount).unwrap();
        assert_ne!(other.build_volume, placed.build_volume);
        assert!(
            placed
                .verify(probe_vault.folder())
                .unwrap_err()
                .to_string()
                .contains("workspace volume changed")
        );

        // Restoring original directory succeeds.
        fs::remove_dir_all(&mount).unwrap();
        fs::rename(&saved, &mount).unwrap();
        placed.verify(probe_vault.folder()).unwrap();

        // Part B: Switching sandbox.workspace.placement (SplitBuildVolume <-> VaultBesideStore).
        let mut vault = p29_vault_with_sandbox();
        let build_disk = Machine::new();
        let build_mount = build_disk.folder().join("split-build");
        fs::create_dir(&build_mount).unwrap();
        let vault_dir = vault.machine.data();
        let home = Place::whole_world(Id::of(START_ON_VOLUME, &[b"placement-home"]));
        let row_kept = vault.keep_record("kept-row", home);
        let row_revoked = vault.keep_record("revoked-row", home);

        let domain = Id::of(START_ON_VOLUME, &[b"domain"]);
        let root_main = Id::of(START_ON_VOLUME, &[b"root-main"]);
        let root_retired = Id::of(START_ON_VOLUME, &[b"root-retired"]);
        let root_revoked = Id::of(START_ON_VOLUME, &[b"root-revoked"]);
        let who = FolderLease {
            row: row_kept.clone(),
            machine: domain,
            attempt: Id::of(START_ON_VOLUME, &[b"attempt"]),
        };
        let files: WorkspaceInputs<'_> =
            [("kept.txt".into(), (row_kept.clone(), b"base".as_slice()))].into();
        let mixed_files: WorkspaceInputs<'_> = [
            ("kept.txt".into(), (row_kept.clone(), b"base".as_slice())),
            (
                "secret.txt".into(),
                (row_revoked.clone(), b"erase-me".as_slice()),
            ),
        ]
        .into();

        // 1. Start on SplitBuildVolume: create clean slot, interrupted Retired slot, and revoked Dirty slot.
        let pool_split =
            WorkspacePool::open(vault.host().gate(), &vault_dir, &build_mount).unwrap();
        let ws_clean = pool_split
            .materialize(who.clone(), root_main, domain, &files)
            .unwrap();
        let split_clean_id = ws_clean.lease.slot_id;
        let split_clean_root = ws_clean.lease.root();
        drop(ws_clean);

        let ws_retired = pool_split
            .materialize(who.clone(), root_retired, domain, &files)
            .unwrap();
        let split_retired_id = ws_retired.lease.slot_id;
        let split_retired_root = ws_retired.lease.root();
        drop(ws_retired);

        let mut ws_revoked = pool_split
            .materialize(who.clone(), root_revoked, domain, &mixed_files)
            .unwrap();
        let split_revoked_id = ws_revoked.lease.slot_id;
        let split_revoked_root = ws_revoked.lease.root();
        let rev_src = ws_revoked.start_build().unwrap().join("src");
        fs::write(rev_src.join("kept.txt"), b"edited-before-switch").unwrap();
        ws_revoked.checkpoint().unwrap();
        drop(ws_revoked);
        vault.erase(&row_revoked, home);

        // 2. Owner switches placement to VaultBesideStore; publish interrupted Retired right before open.
        vault.put_setting(
            keys::WORKSPACE_PLACEMENT,
            SettingValue::Name(Name::parse(values::VAULT_BESIDE_STORE).unwrap()),
        );
        {
            let lock = WorkspaceJournal::acquire(&vault_dir, split_retired_id).unwrap();
            let mut lease = lock.read().unwrap().unwrap();
            lease.state = WorkspaceState::Retired;
            lock.publish(&lease).unwrap();
        }
        let pool_beside =
            WorkspacePool::open(vault.host().gate(), &vault_dir, &build_mount).unwrap();
        // Settle finished both prior-placement Retired and revoked Dirty leases!
        assert!(
            pool_beside
                .startup_pressure()
                .contains(&Pressure::CleanReclaimed(split_retired_id))
        );
        assert!(!split_retired_root.exists());
        assert_eq!(
            MaterializationLeaseV1::metadata(&vault_dir, split_retired_id).unwrap(),
            None
        );
        let rescue_digest = pool_beside
            .startup_pressure()
            .iter()
            .find_map(|p| match p {
                Pressure::RescueAck(id, hash) if *id == split_revoked_id => Some(*hash),
                _ => None,
            })
            .expect("prior-placement revoked slot rescued");
        assert!(!split_revoked_root.exists());
        assert_eq!(
            pool_beside
                .restore(split_revoked_id)
                .unwrap()
                .get("kept.txt"),
            Some(&Some(b"edited-before-switch".to_vec()))
        );
        pool_beside
            .restored(split_revoked_id, rescue_digest)
            .unwrap();

        // Same (lease, root, domain) materializes cleanly on VaultBesideStore with a distinct slot_id.
        let ws_beside = pool_beside
            .materialize(who.clone(), root_main, domain, &files)
            .unwrap();
        assert_ne!(ws_beside.lease.slot_id, split_clean_id);
        drop(ws_beside);

        // Reclaim can also reclaim clean leases from the prior placement.
        let reclaimed = pool_beside.reclaim(Pressure::Enospc).unwrap();
        assert!(reclaimed.contains(&Pressure::CleanReclaimed(split_clean_id)));
        assert!(!split_clean_root.exists());

        // 3. Switch back to SplitBuildVolume and verify unmounted prior placement pins without locking out open.
        vault.put_setting(
            keys::WORKSPACE_PLACEMENT,
            SettingValue::Name(Name::parse(values::SPLIT_BUILD_VOLUME).unwrap()),
        );
        let pool_split2 =
            WorkspacePool::open(vault.host().gate(), &vault_dir, &build_mount).unwrap();
        let ws_back = pool_split2
            .materialize(who.clone(), root_main, domain, &files)
            .unwrap();
        let back_id = ws_back.lease.slot_id;
        drop(ws_back);

        vault.put_setting(
            keys::WORKSPACE_PLACEMENT,
            SettingValue::Name(Name::parse(values::VAULT_BESIDE_STORE).unwrap()),
        );
        {
            let lock = WorkspaceJournal::acquire(&vault_dir, back_id).unwrap();
            let mut lease = lock.read().unwrap().unwrap();
            lease.state = WorkspaceState::Retired;
            lock.publish(&lease).unwrap();
        }
        let unmounted = build_disk.folder().join("unmounted");
        fs::rename(&build_mount, &unmounted).unwrap();
        let pool_beside2 =
            WorkspacePool::open(vault.host().gate(), &vault_dir, &build_mount).unwrap();
        assert!(
            pool_beside2
                .startup_pressure()
                .iter()
                .any(|p| matches!(p, Pressure::Pinned(id, _) if *id == back_id))
        );
        assert!(
            MaterializationLeaseV1::metadata(&vault_dir, back_id)
                .unwrap()
                .is_some()
        );

        fs::rename(&unmounted, &build_mount).unwrap();
        let settled = pool_beside2.settle().unwrap();
        assert_eq!(settled, vec![Pressure::CleanReclaimed(back_id)]);
        assert_eq!(
            MaterializationLeaseV1::metadata(&vault_dir, back_id).unwrap(),
            None
        );
    }

    #[test]
    fn p29_interrupted_retire_finishes_on_store_open_without_folders_dir_and_on_pool_settle() {
        use core_secret::FileKey;
        use core_store::Store;
        use std::sync::Arc;

        let policy = p29_test_policy();
        let id = Id::of(START_ON_VOLUME, &[b"retire-root"]);
        let row = RowKey::by_id(Name::new("test.source"), id);
        let who = FolderLease {
            row: row.clone(),
            machine: id,
            attempt: id,
        };
        let files: WorkspaceInputs<'_> = [("a".into(), (row, b"data".as_slice()))].into();

        // (a) Store::open alone finishes an interrupted Retired slot even when `folders/` never existed.
        let vault_a = Machine::new();
        let disk_a = Machine::new();
        let fk = Arc::new(FileKey::generate());
        {
            let (_store, _w) = Store::open(vault_a.folder(), fk.clone(), "p29-retire").unwrap();
        }
        assert!(!vault_a.folder().join("folders").exists());

        let pool_a = WorkspacePool::placed(policy, vault_a.folder(), disk_a.folder()).unwrap();
        let ws_a = pool_a.materialize(who.clone(), id, id, &files).unwrap();
        let slot_a = ws_a.lease.slot_id;
        let root_a = ws_a.lease.root();
        drop(ws_a);

        let (rescue_a, reserve_a) = {
            let lock = WorkspaceJournal::acquire(vault_a.folder(), slot_a).unwrap();
            let rescue = lock.reservoir();
            let reserve = rescue.with_extension("reserve");
            fs::write(&rescue, b"stale-rescue").unwrap();
            let mut lease = lock.read().unwrap().unwrap();
            lease.state = WorkspaceState::Retired;
            lock.publish(&lease).unwrap();
            (rescue, reserve)
        };
        assert!(!vault_a.folder().join("folders").exists());
        assert!(root_a.exists() && rescue_a.exists() && reserve_a.exists());

        let (_store, _w) = Store::open(vault_a.folder(), fk, "p29-retire").unwrap();
        assert!(!root_a.exists());
        assert!(!rescue_a.exists());
        assert!(!reserve_a.exists());
        assert_eq!(
            MaterializationLeaseV1::metadata(vault_a.folder(), slot_a).unwrap(),
            None
        );
        assert!(!vault_a.folder().join("folders").exists());

        // (b) Without reopening Store, WorkspacePool::settle() finishes interrupted Retired and frees slot for reuse.
        let vault_b = Machine::new();
        let disk_b = Machine::new();
        let pool_b = WorkspacePool::placed(policy, vault_b.folder(), disk_b.folder()).unwrap();
        let ws_b = pool_b.materialize(who.clone(), id, id, &files).unwrap();
        let slot_b = ws_b.lease.slot_id;
        let root_b = ws_b.lease.root();
        drop(ws_b);

        let (rescue_b, reserve_b) = {
            let lock = WorkspaceJournal::acquire(vault_b.folder(), slot_b).unwrap();
            let rescue = lock.reservoir();
            let reserve = rescue.with_extension("reserve");
            fs::write(&rescue, b"stale-rescue").unwrap();
            let mut lease = lock.read().unwrap().unwrap();
            lease.state = WorkspaceState::Retired;
            lock.publish(&lease).unwrap();
            (rescue, reserve)
        };
        assert!(matches!(
            pool_b.materialize(who.clone(), id, id, &files),
            Err(WorkspaceError::Dirty(found)) if found == slot_b
        ));

        let settled = pool_b.settle().unwrap();
        assert_eq!(settled, vec![Pressure::CleanReclaimed(slot_b)]);
        assert!(!root_b.exists());
        assert!(!rescue_b.exists());
        assert!(!reserve_b.exists());
        assert_eq!(
            MaterializationLeaseV1::metadata(vault_b.folder(), slot_b).unwrap(),
            None
        );

        let reused = pool_b.materialize(who, id, id, &files).unwrap();
        assert_eq!(reused.lease.slot_id, slot_b);
        assert_eq!(reused.report.provenance, CacheProvenance::Cold);
    }
}
