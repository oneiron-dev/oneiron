//! Signed job admission on one machine. The host owns a dedicated directory; every decision
//! takes a fresh lock on that directory (not on the snapshot that gets replaced). The manager
//! owns the lifetime of the unit, including while there is no host running.

pub mod stage;
pub mod volume;

use super::local_scope::measure::{CapacityReport, Footprint};
use super::rented::{Funding, Reservation};
use crate::pool::booking::{
    Admission, Compile, Decision, FENCED, Placement, Policy, QUEUED, place_compile,
};
use core_base::register::Refusal;
use core_base::{Id, Purpose};
use core_gate::effect::{EgressEvidence, SendPermit};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_rows::scope::Moment;
use core_secret::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use volume::{START_ON_VOLUME, Selection, VolumeLease};

pub const START: Purpose = Purpose::new("host.job.start");
pub const STOP: Purpose = Purpose::new("host.job.stop");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resource {
    Cpu,
    /// A device the job has alone.
    WholeDevice(String),
    /// A device of `of_mib` MiB of memory that the job shares, and what it states it takes of them: others that share it
    /// run beside this one while all that is stated fits.
    SharedDevice {
        name: String,
        memory_mib: u64,
        of_mib: u64,
    },
}

impl Resource {
    /// The device the job has, alone or beside others.
    pub fn device(&self) -> Option<&str> {
        match self {
            Resource::Cpu => None,
            Resource::WholeDevice(name) | Resource::SharedDevice { name, .. } => Some(name),
        }
    }

    /// What the job states it takes of a device it shares.
    fn shared_mib(&self) -> Option<u64> {
        match self {
            Resource::SharedDevice { memory_mib, .. } => Some(*memory_mib),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub key: Id,
    pub issuer: MachineId,
    pub generation: u64,
    pub order: Id,
    pub attempt: u16,
    pub pin: ContentHash,
    pub starter: Id,
    pub machine: MachineId,
    pub resource: Resource,
    pub threads: u32,
    pub memory_bytes: u64,
    pub disk_bytes: u64,
    pub entry: PathBuf,
    pub args: Vec<String>,
    pub valid_from: Moment,
    pub expires: Moment,
    pub cutoff: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub now: Moment,
    pub issuer: MachineId,
    pub signer: PublicKey,
    pub generation: u64,
    pub starter: Id,
    pub machine: MachineId,
    pub enabled: bool,
    pub paused: bool,
    pub draining: bool,
    pub available: bool,
    pub free_threads: u32,
    pub free_bytes: u64,
    pub free_disk: u64,
    pub free_devices: Vec<String>,
}

/// Observations are taken under the journal lock. The free budgets are before journal leases.
pub trait Environment {
    fn observe(&self, key: Id) -> Result<Facts, Error>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Intent,
    Running,
    Stopping,
    Uncertain,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub key: Id,
    pub request: Request,
    pub unit: String,
    pub lease: Option<Id>,
    pub state: State,
    /// The volume of a job that was started on one, until its folder there is proved empty: the payload goes to that
    /// root and to no other. `None` for a request that has the scalar alone.
    pub volume: Option<VolumeLease>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Running,
    EmptyClean,
    Unknown,
}

/// Called under the journal lock. Run only the pinned bytes and enforce the signed cutoff
/// independently of this host. Report `EmptyClean` only when the entire unit is gone, cannot
/// start later and holds no resources. A missing observation alone is `Unknown`. `create`
/// answers `Barred` only when it refused to run the unit and the same holds of it.
pub trait UnitManager {
    fn create(&self, intent: &Record) -> Result<(), Error>;
    fn inspect(&self, unit: &str) -> Result<Probe, Error>;
    fn stop(&self, unit: &str) -> Result<(), Error>;
    /// Kills the whole unit at once, also while it is stopping. A manager that cannot answers an error, never `Ok`.
    fn kill(&self, _unit: &str) -> Result<(), Error> {
        Err(Error::Uncertain)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Io,
    Invalid,
    Authority,
    Expired,
    Pin,
    Disabled,
    Capacity,
    Conflict,
    Closed,
    Uncertain,
    /// Nobody can vouch for the volume now. It is not full: `Capacity` is.
    NoAnswer,
    /// The leased place is another volume than it was.
    Moved,
    /// The unit was refused at its release, or its host failed to make or start it: it never ran,
    /// and its job is closed.
    Barred,
}
/// A handle, not a cache. Different handles and processes share the same writer lock.
#[derive(Debug)]
pub struct Journal {
    dir: PathBuf,
    machine: MachineId,
}

// A lease is not separately writable. Every state except Closed reserves the whole request.
#[derive(Serialize, Deserialize)]
struct Job {
    request: Request,
    state: State,
}

impl Job {
    fn live(&self) -> bool {
        self.state != State::Closed
    }

    fn record(&self, volume: Option<VolumeLease>) -> Record {
        let key = self.request.key;
        Record {
            key,
            request: self.request.clone(),
            unit: format!("oneiron-job-{}", key.to_hex()),
            lease: self.live().then_some(key),
            state: self.state.clone(),
            volume,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    machine: MachineId,
    jobs: BTreeMap<Id, Job>,
    /// Behind the rest of the image, and only when there are any: an image without them has the bytes it always had.
    /// A lease here outlives the `Closed` of its job, until the volume is proved to hold nothing of it.
    #[serde(skip)]
    volumes: BTreeMap<Id, VolumeLease>,
    #[serde(skip)]
    compiles: BTreeMap<Id, Slot>,
    #[serde(skip)]
    nested: BTreeMap<Id, Nested>,
}

/// The shell lends its tokens to its guests. Concurrent guests must fit together;
/// the last verified exit restores the original width, even across a reopen.
#[derive(Serialize, Deserialize)]
struct Nested {
    baseline: u32,
    // Guest order -> (supervised group, width).
    guests: BTreeMap<Id, (u32, u32)>,
}

impl Nested {
    fn in_use(&self) -> u32 {
        self.guests.values().map(|g| g.1).sum()
    }
}

fn io(_: std::io::Error) -> Error {
    Error::Io
}

impl Snapshot {
    fn read(dir: &Path) -> Result<Self, Error> {
        let bytes = fs::read(dir.join("jobs")).map_err(io)?;
        let (digest, body) = bytes.split_first_chunk::<32>().ok_or(Error::Io)?;
        if ContentHash::of(body).0 != *digest {
            return Err(Error::Io);
        }
        let (mut snapshot, rest) =
            postcard::take_from_bytes::<Self>(body).map_err(|_| Error::Io)?;
        if !rest.is_empty() {
            let (volumes, tail) = postcard::take_from_bytes(rest).map_err(|_| Error::Io)?;
            snapshot.volumes = volumes;
            if !tail.is_empty() {
                let (compiles, rest) = postcard::take_from_bytes(tail).map_err(|_| Error::Io)?;
                snapshot.compiles = compiles;
                if !rest.is_empty() {
                    snapshot.nested = postcard::from_bytes(rest).map_err(|_| Error::Io)?;
                }
            }
        }
        if fs::read(dir.join("owner")).map_err(io)? != snapshot.machine.id().to_stored() {
            return Err(Error::Io);
        }
        Ok(snapshot)
    }

    fn image(&self) -> Result<Vec<u8>, Error> {
        let mut body = postcard::to_allocvec(self).map_err(|_| Error::Io)?;
        if !self.volumes.is_empty() || !self.compiles.is_empty() {
            body.extend(postcard::to_allocvec(&self.volumes).map_err(|_| Error::Io)?);
        }
        if !self.compiles.is_empty() {
            body.extend(postcard::to_allocvec(&self.compiles).map_err(|_| Error::Io)?);
            if !self.nested.is_empty() {
                body.extend(postcard::to_allocvec(&self.nested).map_err(|_| Error::Io)?);
            }
        }
        Ok(body)
    }

    fn record(&self, key: Id) -> Option<Record> {
        let volume = self.volumes.get(&key).cloned();
        self.jobs.get(&key).map(|job| job.record(volume))
    }
}

/// Read one published image without taking the writer lock, even inside a manager call.
pub fn committed(dir: &Path, key: Id) -> Result<Option<Record>, Error> {
    Ok(Snapshot::read(dir)?.record(key))
}

const CUDA_LOCK: &str = "local-cuda.lock";

/// A shared probe does not contend with other readers. Only a missing file
/// (no inference launches yet) or a successful probe proves the cards free.
pub(super) fn cuda_held(dir: &Path) -> bool {
    match File::open(dir.join(CUDA_LOCK)) {
        Ok(file) => file.try_lock_shared().is_err(),
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

struct Locked<'a> {
    dir: &'a Path,
    directory: File,
    snapshot: Snapshot,
}

impl Journal {
    pub fn machine(&self) -> MachineId {
        self.machine
    }

    pub fn init(dir: &Path, machine: MachineId) -> Result<Self, Error> {
        let journal = Self {
            dir: dir.canonicalize().map_err(io)?,
            machine,
        };
        let directory = journal.lock_directory()?;
        if fs::read_dir(&journal.dir).map_err(io)?.next().is_some() {
            return Err(Error::Io);
        }
        // The permanent owner file also prevents re-initialization after a lost snapshot.
        let mut owner = File::create_new(journal.dir.join("owner")).map_err(io)?;
        owner.write_all(&machine.id().to_stored()).map_err(io)?;
        owner.sync_all().map_err(io)?;
        Locked {
            dir: &journal.dir,
            directory,
            snapshot: Snapshot {
                machine,
                jobs: BTreeMap::new(),
                volumes: BTreeMap::new(),
                compiles: BTreeMap::new(),
                nested: BTreeMap::new(),
            },
        }
        .sync()?;
        Ok(journal)
    }

    pub fn open(dir: &Path, machine: MachineId) -> Result<Self, Error> {
        let journal = Self {
            dir: dir.canonicalize().map_err(io)?,
            machine,
        };
        journal.lock()?;
        Ok(journal)
    }

    /// Neon currently has no card selector. Hold the whole CUDA set, not a
    /// guessed ordinal. Check the durable jobs and take the transient lock under
    /// the same writer lock as `check_device`, including across journal handles.
    /// This file is never unlinked: the open description, not its existence,
    /// owns the reservation and a host exit cannot strand one.
    pub(super) fn lease_cuda(&self) -> Result<File, Error> {
        let locked = self.lock()?;
        if locked
            .snapshot
            .jobs
            .values()
            .any(|job| job.live() && job.request.resource.device().is_some())
        {
            return Err(Error::Capacity);
        }
        let lease = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join(CUDA_LOCK))
            .map_err(io)?;
        lease.try_lock().map_err(|why| match why {
            fs::TryLockError::WouldBlock => Error::Capacity,
            fs::TryLockError::Error(_) => Error::Io,
        })?;
        Ok(lease)
    }

    fn lock_directory(&self) -> Result<File, Error> {
        let directory = File::open(&self.dir).map_err(io)?;
        directory.lock().map_err(io)?;
        Ok(directory)
    }

    fn lock(&self) -> Result<Locked<'_>, Error> {
        let directory = self.lock_directory()?;
        let snapshot = Snapshot::read(&self.dir)?;
        if snapshot.machine != self.machine {
            return Err(Error::Authority);
        }
        Ok(Locked {
            dir: &self.dir,
            directory,
            snapshot,
        })
    }

    pub fn start(
        &self,
        req: &Request,
        signature: &Signature,
        env: &dyn Environment,
        manager: &dyn UnitManager,
    ) -> Result<Record, Error> {
        let mut locked = self.lock()?;
        let facts = locked.authorize_start(req, None, signature, env)?;
        if let Some(record) = locked.snapshot.record(req.key) {
            return match (&record.state, &record.volume) {
                (State::Closed, _) => Err(Error::Closed),
                (_, Some(_)) => Err(Error::Conflict),
                (_, None) => Ok(record),
            };
        }
        locked.check_fit(req, facts, None)?;
        locked.launch(req, manager)
    }

    pub fn status(&self, key: Id, manager: &dyn UnitManager) -> Result<Option<Record>, Error> {
        self.lock()?.status(key, manager)
    }

    pub fn stop(
        &self,
        req: &Request,
        signature: &Signature,
        env: &dyn Environment,
        manager: &dyn UnitManager,
    ) -> Result<Record, Error> {
        self.stop_by(req, signature, env, |unit| manager.stop(unit))
    }

    /// The force stop: the same journal steps under the same signature, and the whole unit is killed at once.
    pub fn kill(
        &self,
        req: &Request,
        signature: &Signature,
        env: &dyn Environment,
        manager: &dyn UnitManager,
    ) -> Result<Record, Error> {
        self.stop_by(req, signature, env, |unit| manager.kill(unit))
    }

    fn stop_by(
        &self,
        req: &Request,
        signature: &Signature,
        env: &dyn Environment,
        ask: impl FnOnce(&str) -> Result<(), Error>,
    ) -> Result<Record, Error> {
        let mut locked = self.lock()?;
        locked.authorize(req, None, signature, STOP, env)?;
        if !locked.snapshot.jobs.get(&req.key).is_some_and(Job::live) {
            return locked.publish(req, State::Closed);
        }
        let record = locked.publish(req, State::Stopping)?;
        ask(&record.unit).map_err(|_| Error::Uncertain)?;
        Ok(record)
    }
}

impl Locked<'_> {
    fn sync(&self) -> Result<(), Error> {
        // Only the renamed file is authoritative. A crash can leave a partial staging file;
        // the next writer under this same lock replaces it, never promotes it on recovery.
        let body = self.snapshot.image()?;
        let next = self.dir.join("jobs.next");
        let mut file = File::create(&next).map_err(io)?;
        file.write_all(&ContentHash::of(&body).0).map_err(io)?;
        file.write_all(&body).map_err(io)?;
        file.sync_all().map_err(io)?;
        fs::rename(next, self.dir.join("jobs")).map_err(io)?;
        self.directory.sync_all().map_err(io)
    }

    fn publish(&mut self, req: &Request, state: State) -> Result<Record, Error> {
        if let Some(record) = self.snapshot.record(req.key)
            && record.state == state
        {
            return Ok(record);
        }
        let job = Job {
            request: req.clone(),
            state,
        };
        let record = job.record(self.snapshot.volumes.get(&req.key).cloned());
        self.snapshot.jobs.insert(req.key, job);
        self.sync()?;
        Ok(record)
    }

    /// The intent, with everything it reserves, is on the disk before the manager hears of the job.
    fn launch(&mut self, req: &Request, manager: &dyn UnitManager) -> Result<Record, Error> {
        let intent = self.publish(req, State::Intent)?;
        let create = || manager.create(&intent);
        let created = match core_gate::effect::SendPermit::current() {
            Some(p) => p.present(create).unwrap_or(Err(Error::Barred)),
            None => create(),
        };
        match created {
            Ok(()) => self.publish(req, State::Running),
            Err(Error::Barred) => {
                self.publish(req, State::Closed)?;
                Err(Error::Barred)
            }
            Err(_) => {
                self.publish(req, State::Uncertain)?;
                Err(Error::Uncertain)
            }
        }
    }

    fn status(&mut self, key: Id, manager: &dyn UnitManager) -> Result<Option<Record>, Error> {
        let Some(record) = self.snapshot.record(key) else {
            return Ok(None);
        };
        if record.state == State::Closed {
            return Ok(Some(record));
        }
        let stopping = record.state == State::Stopping;
        let state = match manager.inspect(&record.unit) {
            Ok(Probe::EmptyClean) => State::Closed,
            Ok(Probe::Running) if stopping => State::Stopping,
            Ok(Probe::Running) => State::Running,
            Ok(Probe::Unknown) | Err(_) => {
                if !stopping {
                    self.publish(&record.request, State::Uncertain)?;
                }
                return Err(Error::Uncertain);
            }
        };
        self.publish(&record.request, state).map(Some)
    }

    fn authorize_start(
        &self,
        req: &Request,
        selection: Option<&Selection>,
        signature: &Signature,
        env: &dyn Environment,
    ) -> Result<Facts, Error> {
        let purpose = selection.map_or(START, |_| START_ON_VOLUME);
        let facts = self.authorize(req, selection, signature, purpose, env)?;
        if facts.now >= req.cutoff {
            return Err(Error::Expired);
        }
        Ok(facts)
    }

    fn authorize(
        &self,
        req: &Request,
        selection: Option<&Selection>,
        signature: &Signature,
        purpose: Purpose,
        env: &dyn Environment,
    ) -> Result<Facts, Error> {
        let facts = env.observe(req.key)?;
        if !req.entry.is_absolute() || req.entry.to_str().is_none() {
            return Err(Error::Invalid);
        }
        let bytes = postcard::to_allocvec(req).map_err(|_| Error::Invalid)?;
        let signed = match selection {
            Some(selection) => postcard::to_allocvec(&(req, selection)),
            None => Ok(bytes.clone()),
        };
        let signed = signed.map_err(|_| Error::Invalid)?;
        if req.machine != self.snapshot.machine
            || req.machine != facts.machine
            || req.issuer != facts.issuer
            || req.generation != facts.generation
            || req.starter != facts.starter
            || !core_secret::verify(&facts.signer, purpose, &signed, signature)
        {
            return Err(Error::Authority);
        }
        if facts.now < req.valid_from || facts.now >= req.expires {
            return Err(Error::Expired);
        }
        // Path equality normalizes some spellings; bind the exact signed bytes instead.
        if let Some(job) = self.snapshot.jobs.get(&req.key)
            && postcard::to_allocvec(&job.request).map_err(|_| Error::Io)? != bytes
        {
            return Err(Error::Conflict);
        }
        if req.threads == 0
            || req.memory_bytes == 0
            || req.disk_bytes == 0
            || req.resource.device().map(str::trim) == Some("")
        {
            return Err(Error::Invalid);
        }
        Ok(facts)
    }

    /// The guards of every job. The scalar disk is that of a job with no selection: a named volume is judged by its
    /// own map, whatever the scalar says.
    fn check_fit(
        &self,
        req: &Request,
        mut facts: Facts,
        selection: Option<&Selection>,
    ) -> Result<(), Error> {
        let entry = fs::read(&req.entry).map_err(|_| Error::Pin)?;
        if ContentHash::of(&entry) != req.pin {
            return Err(Error::Pin);
        }
        if !facts.enabled || facts.paused || facts.draining || !facts.available {
            return Err(Error::Disabled);
        }
        if let Some(name) = req.resource.device() {
            self.check_device(name, &req.resource, &facts)?;
        }
        for job in self.snapshot.jobs.values().filter(|job| job.live()) {
            let held = &job.request;
            facts.free_threads = facts.free_threads.saturating_sub(held.threads);
            facts.free_bytes = facts.free_bytes.saturating_sub(held.memory_bytes);
            if !self.snapshot.volumes.contains_key(&held.key) {
                facts.free_disk = facts.free_disk.saturating_sub(held.disk_bytes);
            }
        }
        let reserved = self.snapshot.compile_load(req.machine.id());
        facts.free_threads = facts.free_threads.saturating_sub(reserved.tokens);
        facts.free_bytes = facts.free_bytes.saturating_sub(reserved.ram);
        facts.free_disk = facts.free_disk.saturating_sub(reserved.disk);
        self.charge_scalar(&mut facts);
        if req.threads > facts.free_threads
            || req.memory_bytes > facts.free_bytes
            || (selection.is_none() && req.disk_bytes > facts.free_disk)
        {
            return Err(Error::Capacity);
        }
        Ok(())
    }

    /// The device is free here, and no live job on it stands against this one: one that has the device alone stands
    /// against every other, and those that share it state no more memory together than it has.
    fn check_device(&self, name: &str, resource: &Resource, facts: &Facts) -> Result<(), Error> {
        if cuda_held(self.dir) {
            return Err(Error::Capacity);
        }
        let live = self.snapshot.jobs.values().filter(|job| job.live());
        let mut there = live
            .map(|job| &job.request.resource)
            .filter(|held| held.device() == Some(name));
        let fits = match resource {
            Resource::SharedDevice { of_mib, .. } => there
                .chain([resource])
                .try_fold(0_u64, |sum, one| sum.checked_add(one.shared_mib()?))
                .is_some_and(|sum| sum <= *of_mib),
            _ => there.next().is_none(),
        };
        let free = facts.free_devices.iter().any(|device| device == name);
        (free && fits).then_some(()).ok_or(Error::Capacity)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DispatchFence {
    Local,
    Bound {
        request: Id,
    },
    Presented {
        term: u64,
        executor: Id,
        epoch: u64,
        request: Id,
        witnessed: bool,
    },
}

impl DispatchFence {
    fn presented(permit: &SendPermit) -> Self {
        let binding = permit.binding();
        Self::Presented {
            term: binding.term,
            executor: binding.executor,
            epoch: binding.executor_epoch,
            request: binding.request,
            witnessed: matches!(permit.evidence(), EgressEvidence::Witnessed(_)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub job: Compile,
    pub placement: Placement,
    pub state: State,
    pub fence: DispatchFence,
    /// Exposure, not a claim that a lost ACK cost nothing.
    pub reservation: Option<Reservation>,
    /// The process group of a local job; an external unit is addressed by
    /// (order, peer, slot, generation) in the provider journal.
    group: Option<u32>,
    pub recovery: Vec<RecoveryStep>,
    pub(crate) stalled: Option<super::process::Progress>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecoveryStep {
    Inspect,
    Checkpoint,
    Terminate,
}

impl Snapshot {
    fn live_slots(&self, peer: Id) -> impl Iterator<Item = &Slot> {
        self.compiles
            .values()
            .filter(move |s| s.state != State::Closed && s.placement.report.peer == peer)
    }

    fn compile_load(&self, peer: Id) -> Footprint {
        let mut held = Footprint::default();
        for slot in self.live_slots(peer) {
            held.reserve(slot.job.need);
        }
        held
    }

    fn remaining(&self, mut r: CapacityReport) -> Option<CapacityReport> {
        if self
            .live_slots(r.peer)
            .any(|s| s.placement.report.slot == r.slot)
        {
            return None;
        }
        r.reserved.reserve(self.compile_load(r.peer));
        if self.machine.id() == r.peer {
            for job in self.jobs.values().filter(|job| job.live()) {
                let req = &job.request;
                let disk = if self.volumes.contains_key(&req.key) {
                    0
                } else {
                    req.disk_bytes
                };
                r.reserved.reserve(Footprint {
                    tokens: req.threads,
                    ram: req.memory_bytes,
                    disk,
                });
            }
        }
        Some(r)
    }
}

fn unavailable(error: Error) -> Refusal {
    Refusal::new(QUEUED, format!("compile journal: {error:?}"))
}

impl Locked<'_> {
    fn save_slot(&mut self, slot: &Slot) -> Result<(), Refusal> {
        self.snapshot.compiles.insert(slot.job.order, slot.clone());
        self.sync().map_err(unavailable)
    }

    fn select(
        &self,
        job: &Compile,
        decision: Decision,
        now: Moment,
        reports: Vec<CapacityReport>,
        funding: Option<Reservation>,
        fence: DispatchFence,
    ) -> Result<Slot, Refusal> {
        if self.snapshot.jobs.contains_key(&job.order)
            || self.snapshot.compiles.contains_key(&job.order)
        {
            return Err(Refusal::new(
                QUEUED,
                "order already issued; reconcile its unit",
            ));
        }
        let offers = reports
            .into_iter()
            .filter_map(|r| self.snapshot.remaining(r))
            .collect();
        let placement = place_compile(job, decision, now, offers, |r| {
            funding.as_ref().is_some_and(|f| f.covers(r))
        })?;
        let reservation = funding.filter(|f| f.covers(&placement.report));
        Ok(Slot {
            job: job.clone(),
            placement,
            state: State::Intent,
            reservation,
            fence,
            group: None,
            recovery: Vec::new(),
            stalled: None,
        })
    }
}

/// The transport implements one synchronous release at the final exit. It may
/// provision only the confirmed reservation in `slot`. No ACK means unknown.
pub trait Fleet {
    fn observe(&self) -> Result<(Moment, Vec<CapacityReport>), Refusal>;
    fn release(&self, slot: &Slot) -> Probe;
    /// EmptyClean certifies this exact generation cannot start or run again.
    fn inspect(&self, slot: &Slot) -> Probe;
}

impl Journal {
    /// Placement and retry have one entrance. Keep the actual D7 permit, not
    /// an epoch copied out of it, through the last provider/VM operation.
    pub fn dispatch(
        &self,
        job: &Compile,
        grant: &Admission,
        decision: Decision,
        funding: Option<&Funding<'_>>,
        fleet: &dyn Fleet,
        permit: &SendPermit,
    ) -> Result<Slot, Refusal> {
        let binding = permit.binding();
        if !permit.valid() || binding.slot != job.order {
            return Err(Refusal::new(FENCED, "stale Home or executor permit"));
        }
        decision.validate(grant.limits, grant.concurrency)?;
        if decision.prefer.is_some_and(|p| !grant.peers.contains(&p)) {
            return Err(Refusal::new(QUEUED, "preferred peer outside grant"));
        }
        let mut locked = self.lock().map_err(unavailable)?;
        if let Some(slot) = locked.snapshot.compiles.get(&job.order) {
            if slot.job != *job
                || !matches!(slot.fence, DispatchFence::Bound { request } | DispatchFence::Presented { request, .. } if request == binding.request)
            {
                return Err(Refusal::new(QUEUED, "conflicting retry"));
            }
            return Ok(slot.clone());
        }
        let (now, mut reports) = fleet.observe()?;
        reports.retain(|r| grant.peers.contains(&r.peer));
        let payment =
            funding.and_then(|f| f.reservation(job.order, grant.place, now, decision.limits.spend));
        let fence = DispatchFence::Bound {
            request: binding.request,
        };
        let mut slot = locked.select(job, decision, now, reports, payment, fence)?;
        // A crash from here on requires inspection, never another release.
        // Do not report a presented verdict until inside the D7 closure.
        locked.save_slot(&slot)?;
        let result = super::paired_job::present(permit, job.order, || {
            slot.fence = DispatchFence::presented(permit);
            fleet.release(&slot)
        });
        match result {
            Ok(probe) => locked.observed(slot, probe),
            Err(refusal) => {
                // D7 proved the operation never left. There is no provider unit.
                locked.snapshot.compiles.remove(&job.order);
                locked.sync().map_err(unavailable)?;
                Err(refusal)
            }
        }
    }

    /// A definitive purchase receipt for this quote settles the original
    /// take. The caller commits the resulting conditional Line batch; a
    /// duplicate ACK after commit has no writes. Never debit on dispatch.
    pub fn acknowledge_purchase(
        &self,
        funding: &Funding<'_>,
    ) -> Result<core_rows::store::Batch, Refusal> {
        let locked = self.lock().map_err(unavailable)?;
        let reservation = locked
            .snapshot
            .compiles
            .get(&funding.confirmed.order)
            .filter(|slot| matches!(slot.state, State::Running | State::Closed))
            .and_then(|slot| slot.reservation.as_ref())
            .ok_or_else(|| {
                Refusal::new(
                    crate::pool::booking::FUNDING,
                    "no confirmed unit for receipt",
                )
            })?;
        reservation.debit(funding)
    }

    pub fn reconcile(&self, order: Id, fleet: &dyn Fleet) -> Result<Slot, Refusal> {
        let mut locked = self.lock().map_err(unavailable)?;
        let slot = locked
            .snapshot
            .compiles
            .get(&order)
            .filter(|s| s.group.is_none())
            .cloned()
            .ok_or_else(|| Refusal::new(QUEUED, "no external unit for order"))?;
        if slot.state == State::Closed {
            return Ok(slot);
        }
        let probe = fleet.inspect(&slot);
        locked.observed(slot, probe)
    }
}

impl Locked<'_> {
    fn observed(&mut self, mut slot: Slot, probe: Probe) -> Result<Slot, Refusal> {
        let state = match probe {
            Probe::EmptyClean => State::Closed,
            Probe::Running => State::Running,
            Probe::Unknown => State::Uncertain,
        };
        if slot.state != state {
            slot.state = state;
            self.save_slot(&slot)?;
        }
        Ok(slot)
    }
}

/// The CLI and process port open the same host-private directory. The lock
/// spans the observation, durable intent and binding of the child group. An
/// already admitted runner inherits its lease by PID, never by a guest flag.
impl Journal {
    /// Open this user's shared compile journal for scheduled starts too.
    pub fn local() -> Result<Self, Error> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        #[allow(unsafe_code)]
        // SAFETY: geteuid takes no arguments.
        let uid = unsafe { libc::geteuid() };
        let dir = PathBuf::from(format!("/tmp/oneiron-compile-{uid}"));
        let made = fs::DirBuilder::new().mode(0o700).create(&dir);
        if let Err(e) = made
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(Error::Io);
        }
        let meta = dir.symlink_metadata().map_err(io)?;
        if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err(Error::Authority);
        }
        let machine = MachineId::of(&[&meta.dev().to_le_bytes(), &meta.ino().to_le_bytes()]);
        if !dir.join("owner").exists()
            && let Ok(journal) = Self::init(&dir, machine)
        {
            return Ok(journal);
        }
        Self::open(&dir, machine)
    }
}

impl Snapshot {
    fn parent(&self, mut pid: u32) -> Option<Slot> {
        #[cfg(not(target_os = "macos"))]
        use crate::sandbox_run::query_proc_linux as query;
        #[cfg(target_os = "macos")]
        use crate::sandbox_run::query_proc_macos as query;

        if self.compiles.is_empty() {
            return None;
        }
        let owner = |id| {
            self.compiles
                .values()
                .find(|s| s.state == State::Running && s.group == Some(id))
        };
        let mut seen = std::collections::BTreeSet::new();
        while pid != 0 && seen.insert(pid) {
            if let Some(slot) = owner(pid) {
                return Some(slot.clone());
            }
            let process = query(pid as i32)?;
            if let Some(slot) = owner(process.pgid as u32) {
                return Some(slot.clone());
            }
            pid = process.ppid as u32;
        }
        None
    }

    fn release_guests(&mut self, reaped: Option<Id>) {
        self.nested.retain(|order, lease| {
            lease.guests.retain(|id, (group, _)| {
                Some(*id) != reaped && !super::process::group_empty(*group)
            });
            if let Some(parent) = self.compiles.get_mut(order) {
                parent.job.need.tokens = lease.baseline.max(lease.in_use());
            }
            !lease.guests.is_empty()
        });
    }
}

impl Locked<'_> {
    fn inherit<T>(
        &mut self,
        mut parent: Slot,
        job: &Compile,
        report: CapacityReport,
        start: impl FnOnce() -> Result<(T, u32), Refusal>,
    ) -> Result<(T, Slot), Refusal> {
        let order = parent.job.order;
        let held = parent.job.need.tokens;
        let used = self.snapshot.nested.get(&order).map_or(0, Nested::in_use);
        let full = || Refusal::new(QUEUED, "nested jobserver demand exceeds available tokens");
        let width = used
            .checked_add(job.need.tokens)
            .ok_or_else(full)?
            .max(held);
        let live = self.snapshot.remaining(report).ok_or_else(full)?;
        let quota = live.quota.tokens.min(parent.placement.concurrency);
        if quota.saturating_sub(live.reserved.tokens) < width - held {
            return Err(full());
        }
        // Bind the supervised group under the lock. The guest's gate stays
        // closed until the new reservation and its owner are durable.
        let (value, group) = start()?;
        let lease = self.snapshot.nested.entry(order).or_insert_with(|| Nested {
            baseline: held,
            guests: BTreeMap::new(),
        });
        lease.guests.insert(job.order, (group, job.need.tokens));
        parent.job.need.tokens = width;
        self.save_slot(&parent)?;
        Ok((value, parent))
    }
}

#[derive(Debug)]
pub(crate) struct LocalSlot {
    journal: Journal,
    pub slot: Slot,
    order: Id,
}

impl LocalSlot {
    pub(crate) fn start<T>(
        path: &Path,
        job: Compile,
        limits: Policy,
        start: impl FnOnce() -> Result<(T, u32), Refusal>,
    ) -> Result<(T, Self), Refusal> {
        let journal = Journal::local().map_err(unavailable)?;
        Self::start_in(
            journal,
            std::process::id(),
            job,
            limits,
            |peer, job| {
                let bytes = job.order.to_stored();
                let generation = u64::from_le_bytes(bytes[1..9].try_into().expect("id"));
                super::local_scope::measure::Node::proc().compile_capacity(
                    path,
                    peer,
                    job.order,
                    generation,
                    job.affinity,
                )
            },
            start,
        )
    }

    fn start_in<T>(
        journal: Journal,
        pid: u32,
        job: Compile,
        limits: Policy,
        observe: impl FnOnce(Id, &Compile) -> Option<CapacityReport>,
        start: impl FnOnce() -> Result<(T, u32), Refusal>,
    ) -> Result<(T, Self), Refusal> {
        let mut lock = journal.lock().map_err(unavailable)?;
        let snapshot = &mut lock.snapshot;
        snapshot.release_guests(None);
        snapshot.compiles.retain(|order, slot| {
            snapshot.nested.contains_key(order)
                || slot.group.is_none_or(|g| !super::process::group_empty(g))
        });
        let report = observe(journal.machine.id(), &job)
            .ok_or_else(|| Refusal::new(QUEUED, "cannot measure this build volume or host"))?;
        if job.kind == crate::pool::booking::StartKind::Shell
            && let Some(parent) = snapshot.parent(pid)
        {
            let (value, slot) = lock.inherit(parent, &job, report, start)?;
            drop(lock);
            return Ok((
                value,
                Self {
                    journal,
                    slot,
                    order: job.order,
                },
            ));
        }
        let decision = Decision {
            limits,
            concurrency: report.quota.tokens,
            prefer: None,
        };
        decision.validate(limits, report.quota.tokens)?;
        let mut slot = lock.select(
            &job,
            decision,
            report.measured,
            vec![report],
            None,
            DispatchFence::Local,
        )?;
        let permit = SendPermit::current();
        if let Some(p) = &permit {
            slot.fence = DispatchFence::Bound {
                request: p.binding().request,
            };
        }
        slot.group = Some(pid);
        lock.save_slot(&slot)?;
        let started = match permit {
            None => start(),
            Some(p) => p
                .present(|| {
                    slot.fence = DispatchFence::presented(&p);
                    start()
                })
                .ok_or_else(|| Refusal::new(FENCED, "revoked before process start"))
                .and_then(|s| s),
        };
        let (value, group) = match started {
            Ok(pair) => pair,
            Err(e) => {
                lock.snapshot.compiles.remove(&job.order);
                lock.sync().map_err(unavailable)?;
                return Err(e);
            }
        };
        slot.group = Some(group);
        slot.state = State::Running;
        lock.save_slot(&slot)?;
        drop(lock);
        Ok((
            value,
            Self {
                journal,
                slot,
                order: job.order,
            },
        ))
    }

    pub(super) fn rescue_path(&self) -> PathBuf {
        self.journal
            .dir
            .join(format!("rescue-{}.tar", self.order.to_hex()))
    }

    pub(super) fn record(&mut self, step: RecoveryStep) -> Result<(), Refusal> {
        let mut lock = self.journal.lock().map_err(unavailable)?;
        // An outer monitor may still have the baseline slot in hand. Never
        // overwrite a guest reservation or evidence with that stale copy.
        let slot = lock
            .snapshot
            .compiles
            .get_mut(&self.slot.job.order)
            .ok_or_else(|| Refusal::new(QUEUED, "compile slot already reaped"))?;
        slot.stalled = self.slot.stalled;
        slot.recovery.push(step);
        if step == RecoveryStep::Terminate && self.order == slot.job.order {
            slot.state = State::Stopping;
        }
        self.slot = slot.clone();
        lock.sync().map_err(unavailable)
    }

    /// Only the verified group exit (or the supervisor's reap) gives tokens
    /// back. Dropping the host handle on an unknown outcome does not.
    pub(crate) fn reaped(&mut self) -> Result<(), Refusal> {
        let mut lock = self.journal.lock().map_err(unavailable)?;
        let snapshot = &mut lock.snapshot;
        snapshot.release_guests(Some(self.order));
        if self.order == self.slot.job.order
            && !snapshot.nested.contains_key(&self.order)
            && let Some(slot) = snapshot.compiles.remove(&self.order)
        {
            self.slot = slot;
        }
        lock.sync().map_err(unavailable)
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn p30_nested_fenced_child_inherits_and_expands_parent_shell_slot_without_double_charge() {
    use super::local_scope::measure::Supply;
    use super::process::tests::capacity;
    use crate::pool::booking::StartKind;
    use proofs_host::Machine;
    use proofs_host::models::id;
    use proofs_host::program::Staying;
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    let disk = Machine::new();
    let machine = MachineId(id("local"));
    let journal = Journal::init(disk.folder(), machine).unwrap();
    let admit = |pid, group, kind, line| {
        let job = Compile::local(kind, line, std::iter::empty()).unwrap();
        LocalSlot::start_in(
            Journal::open(disk.folder(), machine).unwrap(),
            pid,
            job,
            Policy::default(),
            |_, job| {
                let mut report = capacity(Supply::Home);
                report.slot = job.order;
                Some(report)
            },
            || Ok(((), group)),
        )
        .map(|(_, slot)| slot)
    };
    let mut shell = Staying::started(
        Command::new("sh")
            .args([
                "-c",
                "echo $$; sh -c 'echo $$; read done'; echo true; read end",
            ])
            .process_group(0),
    );
    let parent = shell.hear().as_u64().unwrap() as u32;
    let child = shell.hear().as_u64().unwrap() as u32;
    assert_ne!(parent, child);
    let host = std::process::id();
    let mut outer = admit(host, parent, StartKind::Pack, "sh land.sh").unwrap();
    let mut concurrent = admit(host, host, StartKind::Pack, "cargo build").unwrap();
    let nested = || admit(child, child, StartKind::Shell, "cargo test -j4");
    assert_eq!(nested().unwrap_err().word, QUEUED);
    concurrent.reaped().unwrap();
    let mut guest = nested().unwrap();
    assert_eq!(guest.slot.job.order, outer.slot.job.order);
    let reserved = || {
        let lock = journal.lock().unwrap();
        let snapshot = &lock.snapshot;
        assert_eq!(snapshot.compiles.len(), 1);
        snapshot.compile_load(machine.id()).tokens
    };
    assert_eq!(reserved(), 4);
    shell.tell("done");
    assert_eq!(shell.hear(), true);
    guest.reaped().unwrap();
    assert_eq!(reserved(), 1);
    shell.tell("end");
    assert!(shell.ended().status.success());
    outer.reaped().unwrap();
}
