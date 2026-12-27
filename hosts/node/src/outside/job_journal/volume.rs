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
        let pool = Self::placed(policy, vault, build)?;
        let recovered = pool.settle()?;
        if recovered
            .iter()
            .any(|event| matches!(event, Pressure::Pinned(..)))
        {
            return Err(WorkspaceError::Pressure(recovered));
        }
        Ok(pool)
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
        Ok(Self { placement, policy })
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
        lease.attempt = Id::of(
            Purpose::new("host.workspace.slot"),
            &[
                &lease.attempt.to_stored(),
                &root.to_stored(),
                &domain.to_stored(),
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
            WorkspaceState::Rescued(_) | WorkspaceState::Retired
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
        let mut seen = Inventory::scan(&lease.root())?;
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
                fs::remove_dir_all(&target)?;
                fs::create_dir(&target)?;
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
        let delta = Inventory::scan(&self.lease.root())?.dirty(&self.lease)?;
        self.lease.state = if delta.is_empty() {
            WorkspaceState::Clean
        } else {
            WorkspaceState::Dirty
        };
        self.lock.publish(&self.lease)?;
        if !delta.is_empty()
            && let Err(e) = save(&self.lock, &delta, self.policy.rescue_reserve_bytes)
        {
            self.report
                .pressure
                .push(Pressure::Pinned(self.lease.slot_id, e.to_string()));
        }
        let pool = WorkspacePool {
            placement: self.lease.placement.clone(),
            policy: self.policy,
        };
        if pool.low()? {
            self.report
                .pressure
                .extend(pool.reclaim(Pressure::Headroom)?);
            if pool.low()? {
                self.report
                    .pressure
                    .push(pool.reclaim_one(&self.lock, &mut self.lease, delta)?);
            }
        }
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
        for item in MaterializationLeaseV1::inventory(vault)? {
            if item.placement != self.placement {
                continue;
            }
            let Ok(lock) = WorkspaceJournal::acquire(vault, item.slot_id) else {
                continue;
            };
            let Some(mut lease) = lock.read()? else {
                continue;
            };
            if matches!(
                lease.state,
                WorkspaceState::Rescued(_) | WorkspaceState::Laying | WorkspaceState::Retired
            ) {
                continue;
            }
            match Inventory::scan(&lease.root()).and_then(|seen| seen.dirty(&lease)) {
                Ok(delta) if delta.is_empty() => {
                    events.push(self.reclaim_one(&lock, &mut lease, delta)?);
                }
                Ok(delta) => dirty.push((lock, lease, delta)),
                Err(e) => events.push(Pressure::Pinned(item.slot_id, e.to_string())),
            }
        }
        for (lock, mut lease, delta) in dirty {
            if cause == Pressure::Headroom && !self.low()? {
                break;
            }
            events.push(self.reclaim_one(&lock, &mut lease, delta)?);
        }
        Ok(events)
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
        let digest = match save(lock, &delta, self.policy.rescue_reserve_bytes) {
            Ok(digest) => digest,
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

    /// At restart, finish an ACK interrupted before removal, and rescue the
    /// non-erased edits of revoked builders. Active slots stay owed.
    pub fn settle(&self) -> io::Result<Vec<Pressure>> {
        let vault = &self.placement.vault;
        let mut evidence = Vec::new();
        for item in MaterializationLeaseV1::inventory(vault)? {
            if item.placement != self.placement {
                continue;
            }
            let Ok(lock) = WorkspaceJournal::acquire(vault, item.slot_id) else {
                continue;
            };
            let Some(mut lease) = lock.read()? else {
                continue;
            };
            let erased = lock.erased()?;
            let revoked = erased
                .keys()
                .any(|r| lease.lineage.contains_key(r) || lease.lease.row == *r);
            let delta = match lease.state {
                WorkspaceState::Rescued(hash) => {
                    let delta = restored(&lock.reservoir(), hash)?;
                    lock.remove_build(&lease.placement)?;
                    if !revoked {
                        continue;
                    }
                    delta
                }
                WorkspaceState::Dirty | WorkspaceState::Running if revoked => {
                    Inventory::scan(&lease.root())?.dirty(&lease)?
                }
                _ => continue,
            };
            evidence.push(self.reclaim_one(&lock, &mut lease, delta)?);
        }
        Ok(evidence)
    }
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
}
