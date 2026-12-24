//! Signed job admission on one machine. The host owns a dedicated directory; every decision
//! takes a fresh lock on that directory (not on the snapshot that gets replaced). The manager
//! owns the lifetime of the unit, including while there is no host running.

pub mod stage;
pub mod volume;

use core_base::{Id, Purpose};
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
            snapshot.volumes = postcard::from_bytes(rest).map_err(|_| Error::Io)?;
        }
        if fs::read(dir.join("owner")).map_err(io)? != snapshot.machine.id().to_stored() {
            return Err(Error::Io);
        }
        Ok(snapshot)
    }

    fn image(&self) -> Result<Vec<u8>, Error> {
        let mut body = postcard::to_allocvec(self).map_err(|_| Error::Io)?;
        if !self.volumes.is_empty() {
            body.extend(postcard::to_allocvec(&self.volumes).map_err(|_| Error::Io)?);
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

struct Locked<'a> {
    dir: &'a Path,
    directory: File,
    snapshot: Snapshot,
}

impl Journal {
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
        match manager.create(&intent) {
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
