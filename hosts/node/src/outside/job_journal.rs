//! Signed job admission on one machine. The host owns a dedicated directory; every decision
//! takes a fresh lock on that directory (not on the snapshot that gets replaced). The manager
//! owns the lifetime of the unit, including while there is no host running.

pub mod stage;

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

pub const START: Purpose = Purpose::new("host.job.start");
pub const STOP: Purpose = Purpose::new("host.job.stop");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resource {
    Cpu,
    WholeDevice(String),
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Running,
    EmptyClean,
    Unknown,
}

/// Called under the journal lock. Run only the pinned bytes and enforce the signed cutoff
/// independently of this host. Report `EmptyClean` only when the entire unit is gone, cannot
/// start later and holds no resources. A missing observation alone is `Unknown`.
pub trait UnitManager {
    fn create(&self, intent: &Record) -> Result<(), Error>;
    fn inspect(&self, unit: &str) -> Result<Probe, Error>;
    fn stop(&self, unit: &str) -> Result<(), Error>;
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

    fn record(&self) -> Record {
        let key = self.request.key;
        Record {
            key,
            request: self.request.clone(),
            unit: format!("oneiron-job-{}", key.to_hex()),
            lease: self.live().then_some(key),
            state: self.state.clone(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    machine: MachineId,
    jobs: BTreeMap<Id, Job>,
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
        let snapshot: Self = postcard::from_bytes(body).map_err(|_| Error::Io)?;
        if fs::read(dir.join("owner")).map_err(io)? != snapshot.machine.id().to_stored() {
            return Err(Error::Io);
        }
        Ok(snapshot)
    }
}

/// Read one published image without taking the writer lock, even inside a manager call.
pub fn committed(dir: &Path, key: Id) -> Result<Option<Record>, Error> {
    Ok(Snapshot::read(dir)?.jobs.get(&key).map(Job::record))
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
        let facts = locked.authorize(req, signature, START, env)?;
        if facts.now >= req.cutoff {
            return Err(Error::Expired);
        }
        if let Some(job) = locked.snapshot.jobs.get(&req.key) {
            return if job.live() {
                Ok(job.record())
            } else {
                Err(Error::Closed)
            };
        }
        locked.check_fit(req, facts)?;
        let intent = locked.publish(req, State::Intent)?;
        if manager.create(&intent).is_err() {
            locked.publish(req, State::Uncertain)?;
            return Err(Error::Uncertain);
        }
        locked.publish(req, State::Running)
    }

    pub fn status(&self, key: Id, manager: &dyn UnitManager) -> Result<Option<Record>, Error> {
        let mut locked = self.lock()?;
        let Some(job) = locked.snapshot.jobs.get(&key) else {
            return Ok(None);
        };
        let record = job.record();
        if !job.live() {
            return Ok(Some(record));
        }
        let stopping = record.state == State::Stopping;
        let state = match manager.inspect(&record.unit) {
            Ok(Probe::EmptyClean) => State::Closed,
            Ok(Probe::Running) if stopping => State::Stopping,
            Ok(Probe::Running) => State::Running,
            Ok(Probe::Unknown) | Err(_) => {
                if !stopping {
                    locked.publish(&record.request, State::Uncertain)?;
                }
                return Err(Error::Uncertain);
            }
        };
        locked.publish(&record.request, state).map(Some)
    }

    pub fn stop(
        &self,
        req: &Request,
        signature: &Signature,
        env: &dyn Environment,
        manager: &dyn UnitManager,
    ) -> Result<Record, Error> {
        let mut locked = self.lock()?;
        locked.authorize(req, signature, STOP, env)?;
        if !locked.snapshot.jobs.get(&req.key).is_some_and(Job::live) {
            return locked.publish(req, State::Closed);
        }
        let record = locked.publish(req, State::Stopping)?;
        manager.stop(&record.unit).map_err(|_| Error::Uncertain)?;
        Ok(record)
    }
}

impl Locked<'_> {
    fn sync(&self) -> Result<(), Error> {
        // Only the renamed file is authoritative. A crash can leave a partial staging file;
        // the next writer under this same lock replaces it, never promotes it on recovery.
        let body = postcard::to_allocvec(&self.snapshot).map_err(|_| Error::Io)?;
        let next = self.dir.join("jobs.next");
        let mut file = File::create(&next).map_err(io)?;
        file.write_all(&ContentHash::of(&body).0).map_err(io)?;
        file.write_all(&body).map_err(io)?;
        file.sync_all().map_err(io)?;
        fs::rename(next, self.dir.join("jobs")).map_err(io)?;
        self.directory.sync_all().map_err(io)
    }

    fn publish(&mut self, req: &Request, state: State) -> Result<Record, Error> {
        let jobs = &mut self.snapshot.jobs;
        if let Some(job) = jobs.get(&req.key)
            && job.state == state
        {
            return Ok(job.record());
        }
        let job = Job {
            request: req.clone(),
            state,
        };
        let record = job.record();
        jobs.insert(req.key, job);
        self.sync()?;
        Ok(record)
    }

    fn authorize(
        &self,
        req: &Request,
        signature: &Signature,
        purpose: Purpose,
        env: &dyn Environment,
    ) -> Result<Facts, Error> {
        let facts = env.observe(req.key)?;
        if !req.entry.is_absolute() || req.entry.to_str().is_none() {
            return Err(Error::Invalid);
        }
        let bytes = postcard::to_allocvec(req).map_err(|_| Error::Invalid)?;
        if req.machine != self.snapshot.machine
            || req.machine != facts.machine
            || req.issuer != facts.issuer
            || req.generation != facts.generation
            || req.starter != facts.starter
            || !core_secret::verify(&facts.signer, purpose, &bytes, signature)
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
            || matches!(&req.resource, Resource::WholeDevice(name) if name.trim().is_empty())
        {
            return Err(Error::Invalid);
        }
        Ok(facts)
    }

    fn check_fit(&self, req: &Request, mut facts: Facts) -> Result<(), Error> {
        let entry = fs::read(&req.entry).map_err(|_| Error::Pin)?;
        if ContentHash::of(&entry) != req.pin {
            return Err(Error::Pin);
        }
        if !facts.enabled || facts.paused || facts.draining || !facts.available {
            return Err(Error::Disabled);
        }
        if let Resource::WholeDevice(name) = &req.resource
            && !facts.free_devices.contains(name)
        {
            return Err(Error::Capacity);
        }
        for job in self.snapshot.jobs.values().filter(|job| job.live()) {
            let held = &job.request;
            if req.resource != Resource::Cpu && held.resource == req.resource {
                return Err(Error::Capacity);
            }
            facts.free_threads = facts.free_threads.saturating_sub(held.threads);
            facts.free_bytes = facts.free_bytes.saturating_sub(held.memory_bytes);
            facts.free_disk = facts.free_disk.saturating_sub(held.disk_bytes);
        }
        if req.threads > facts.free_threads
            || req.memory_bytes > facts.free_bytes
            || req.disk_bytes > facts.free_disk
        {
            return Err(Error::Capacity);
        }
        Ok(())
    }
}
