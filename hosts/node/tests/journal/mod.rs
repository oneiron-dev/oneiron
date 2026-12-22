//! A machine's job journal in a folder of the test's, with an issuer whose key signs and a unit manager that starts no
//! process.
#![allow(dead_code)]

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore, Signature};
use host_node::outside::job_journal::*;
use std::cell::{Cell, RefCell};
use std::fs::{File, TryLockError};
use tempfile::{NamedTempFile, TempDir};

pub const ENTRY: &[u8] = b"test entry bytes";

pub fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.job"), &[name.as_bytes()])
}

pub struct Host {
    pub dir: TempDir,
    entry: NamedTempFile,
    pub keys: Keystore,
    signer: KeyHandle,
    /// What the machine observes of itself at each start.
    pub facts: Facts,
    /// What the manager tells of a unit.
    pub unit: Probe,
    pub created: RefCell<Vec<Record>>,
    pub stops: Cell<usize>,
}

impl Host {
    /// The journal of `machine`, or of the machine whose key signs.
    pub fn new(machine: Option<MachineId>) -> (Host, Journal) {
        let (dir, entry) = (tempfile::tempdir().unwrap(), NamedTempFile::new().unwrap());
        std::fs::write(entry.path(), ENTRY).unwrap();
        let mut keys = Keystore::in_memory();
        let signer = keys.generate();
        let public = keys.public(&signer).unwrap();
        let issuer = MachineId::of_key(&public);
        let machine = machine.unwrap_or(issuer);
        let journal = Journal::init(dir.path(), machine).unwrap();
        let facts = Facts {
            now: Moment(100),
            issuer,
            signer: public,
            generation: 3,
            starter: id("starter"),
            machine,
            enabled: true,
            paused: false,
            draining: false,
            available: true,
            free_threads: 8,
            free_bytes: 2048,
            free_disk: 0,
            free_devices: vec!["card-1".into()],
        };
        let host = Host {
            dir,
            entry,
            keys,
            signer,
            facts,
            unit: Probe::Running,
            created: RefCell::default(),
            stops: Cell::new(0),
        };
        (host, journal)
    }

    pub fn request(&self, key: &str, resource: Resource, disk_bytes: u64) -> Request {
        Request {
            key: id(key),
            issuer: self.facts.issuer,
            generation: self.facts.generation,
            order: id("order"),
            attempt: 1,
            pin: ContentHash::of(ENTRY),
            starter: self.facts.starter,
            machine: self.facts.machine,
            resource,
            threads: 2,
            memory_bytes: 501,
            disk_bytes,
            entry: self.entry.path().to_owned(),
            args: vec!["first".into(), "second".into()],
            valid_from: Moment(100),
            expires: Moment(500),
            cutoff: Moment(400),
        }
    }

    pub fn sign(&self, purpose: Purpose, what: &impl serde::Serialize) -> Signature {
        let bytes = postcard::to_allocvec(what).unwrap();
        self.keys.sign(&self.signer, purpose, &bytes).unwrap()
    }

    pub fn start(&self, journal: &Journal, request: &Request) -> Result<Record, Error> {
        journal.start(request, &self.sign(START, request), self, self)
    }

    /// The record on the disk.
    pub fn saved(&self, key: Id) -> Option<Record> {
        committed(self.dir.path(), key).unwrap()
    }

    /// Whoever asks the machine or its manager holds the journal's lock.
    pub fn assert_locked(&self) {
        let taken = File::open(self.dir.path()).unwrap().try_lock();
        assert!(matches!(taken, Err(TryLockError::WouldBlock)));
    }
}

impl Environment for Host {
    fn observe(&self, _key: Id) -> Result<Facts, Error> {
        self.assert_locked();
        Ok(self.facts.clone())
    }
}

/// Whatever it is asked, the record of it stands on the disk first.
impl UnitManager for Host {
    fn create(&self, intent: &Record) -> Result<(), Error> {
        self.assert_locked();
        assert_eq!(
            (&intent.state, self.saved(intent.key).as_ref()),
            (&State::Intent, Some(intent))
        );
        self.created.borrow_mut().push(intent.clone());
        Ok(())
    }

    fn inspect(&self, _unit: &str) -> Result<Probe, Error> {
        self.assert_locked();
        Ok(self.unit)
    }

    fn stop(&self, _unit: &str) -> Result<(), Error> {
        self.assert_locked();
        self.stops.set(self.stops.get() + 1);
        Ok(())
    }
}
