//! Signed local requests and a manager with no actual processes or devices.
use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore, Signature};
use host_node::outside::job_journal::{
    Environment, Error, Facts, Journal, Probe, Record, Request, Resource, START, STOP, State,
    UnitManager, committed,
};
use std::cell::Cell;
use std::fs::{self, File, TryLockError};
use tempfile::TempDir;

fn id(name: &[u8]) -> Id {
    Id::of(Purpose::new("test.job"), &[name])
}

struct Host {
    dir: TempDir,
    _entry: tempfile::NamedTempFile,
    keys: Keystore,
    signer: KeyHandle,
    facts: Facts,
    observations: Cell<usize>,
    creates: Cell<usize>,
    stops: Cell<usize>,
    fail: bool,
    probe: Result<Probe, Error>,
}

const ENTRY: &[u8] = b"test entry bytes";

fn fixture() -> (Host, Journal, Request) {
    let dir = tempfile::tempdir().unwrap();
    let entry = tempfile::NamedTempFile::new().unwrap();
    fs::write(entry.path(), ENTRY).unwrap();
    let mut keys = Keystore::in_memory();
    let signer = keys.generate();
    let public = keys.public(&signer).unwrap();
    let machine = MachineId::of_key(&public);
    let journal = Journal::init(dir.path(), machine).unwrap();
    let req = Request {
        key: id(b"job"),
        issuer: machine,
        generation: 3,
        order: id(b"order"),
        attempt: 1,
        pin: ContentHash::of(ENTRY),
        starter: id(b"starter"),
        machine,
        resource: Resource::WholeDevice("card-1".into()),
        threads: 2,
        memory_bytes: 501,
        disk_bytes: 701,
        entry: entry.path().to_owned(),
        args: vec!["first".into(), "second".into()],
        valid_from: Moment(100),
        expires: Moment(500),
        cutoff: Moment(400),
    };
    let facts = Facts {
        now: req.valid_from,
        issuer: machine,
        signer: public,
        generation: req.generation,
        starter: req.starter,
        machine,
        enabled: true,
        paused: false,
        draining: false,
        available: true,
        free_threads: 8,
        free_bytes: 2048,
        free_disk: 4096,
        free_devices: vec!["card-1".into()],
    };
    let host = Host {
        dir,
        _entry: entry,
        keys,
        signer,
        facts,
        observations: Cell::new(0),
        creates: Cell::new(0),
        stops: Cell::new(0),
        fail: false,
        probe: Ok(Probe::Running),
    };
    (host, journal, req)
}

impl Host {
    fn sign(&self, purpose: Purpose, req: &Request) -> Signature {
        let bytes = postcard::to_allocvec(req).unwrap();
        self.keys.sign(&self.signer, purpose, &bytes).unwrap()
    }

    fn start(&self, journal: &Journal, req: &Request) -> Result<Record, Error> {
        journal.start(req, &self.sign(START, req), self, self)
    }

    fn assert_locked(&self) {
        let contender = File::open(self.dir.path()).unwrap();
        assert!(matches!(
            contender.try_lock(),
            Err(TryLockError::WouldBlock)
        ));
    }

    fn saved(&self, key: Id) -> Record {
        committed(self.dir.path(), key).unwrap().unwrap()
    }
}

impl Environment for Host {
    fn observe(&self, _key: Id) -> Result<Facts, Error> {
        self.assert_locked();
        self.observations.set(self.observations.get() + 1);
        Ok(self.facts.clone())
    }
}

impl UnitManager for Host {
    fn create(&self, intent: &Record) -> Result<(), Error> {
        self.assert_locked();
        assert_eq!(intent.state, State::Intent);
        assert_eq!(intent.lease, Some(intent.key));
        assert_eq!(self.saved(intent.key), *intent);
        self.creates.set(self.creates.get() + 1);
        if self.fail { Err(Error::Io) } else { Ok(()) }
    }

    fn inspect(&self, unit: &str) -> Result<Probe, Error> {
        self.assert_locked();
        assert_eq!(unit, self.saved(id(b"job")).unit);
        self.probe
    }

    fn stop(&self, unit: &str) -> Result<(), Error> {
        self.assert_locked();
        let saved = self.saved(id(b"job"));
        assert_eq!(saved.unit, unit);
        assert_eq!(saved.state, State::Stopping);
        assert_eq!(saved.lease, Some(saved.key));
        self.stops.set(self.stops.get() + 1);
        if self.fail { Err(Error::Io) } else { Ok(()) }
    }
}

#[test]
fn restart_reuses_unit() {
    let (host, journal, req) = fixture();
    let signature = host.sign(START, &req);
    let first = journal.start(&req, &signature, &host, &host).unwrap();
    assert_eq!(first.key, req.key);
    assert_eq!(first.request, req);
    assert_eq!(first.unit, format!("oneiron-job-{}", req.key.to_hex()));
    assert_eq!(first.lease, Some(req.key));
    assert_eq!(first.state, State::Running);
    drop(journal);

    let reopened = Journal::open(host.dir.path(), req.machine).unwrap();
    assert_eq!(host.saved(req.key), first);
    assert_eq!(
        reopened.start(&req, &signature, &host, &host),
        Ok(first.clone())
    );
    assert_eq!(host.observations.get(), 2);
    assert_eq!(reopened.status(req.key, &host), Ok(Some(first.clone())));
    let mut changed = req.clone();
    changed.args.reverse();
    assert_eq!(
        reopened.start(&changed, &signature, &host, &host),
        Err(Error::Authority)
    );
    assert_eq!(host.start(&reopened, &changed), Err(Error::Conflict));
    assert_eq!(host.saved(req.key), first);
    assert_eq!(host.creates.get(), 1);
}

#[test]
fn stop_before_start() {
    let (mut host, journal, mut req) = fixture();
    req.key = id(b"cancelled");
    let stop = host.sign(STOP, &req);
    assert_eq!(
        journal.stop(&req, &host.sign(START, &req), &host, &host),
        Err(Error::Authority)
    );
    assert_eq!(committed(host.dir.path(), req.key), Ok(None));
    let closed = journal.stop(&req, &stop, &host, &host).unwrap();
    assert_eq!(closed.state, State::Closed);
    assert_eq!(closed.lease, None);
    drop(journal);
    let reopened = Journal::open(host.dir.path(), req.machine).unwrap();
    assert_eq!(host.start(&reopened, &req), Err(Error::Closed));
    assert_eq!(host.saved(req.key), closed);
    host.facts.now = req.cutoff;
    host.facts.enabled = false;
    host.facts.free_threads = 0;
    assert_eq!(reopened.stop(&req, &stop, &host, &host), Ok(closed));
    assert_eq!(host.stops.get(), 0);
    assert_eq!(host.creates.get(), 0);
}

#[test]
fn lease_before_manager() {
    let (mut host, journal, req) = fixture();
    let original = host.facts.clone();
    let other_key = host.keys.generate();
    host.facts.signer = host.keys.public(&other_key).unwrap();
    assert_eq!(host.start(&journal, &req), Err(Error::Authority));
    let mut denied = |change: fn(&mut Facts), reason| {
        host.facts = original.clone();
        change(&mut host.facts);
        assert_eq!(host.start(&journal, &req), Err(reason));
        assert_eq!(committed(host.dir.path(), req.key), Ok(None));
    };
    denied(|f| f.issuer = MachineId::of(&[b"other"]), Error::Authority);
    denied(|f| f.machine = MachineId::of(&[b"other"]), Error::Authority);
    denied(|f| f.generation += 1, Error::Authority);
    denied(|f| f.starter = id(b"other"), Error::Authority);
    denied(|f| f.now = Moment(99), Error::Expired);
    denied(|f| f.now = Moment(400), Error::Expired);
    denied(|f| f.enabled = false, Error::Disabled);
    denied(|f| f.paused = true, Error::Disabled);
    denied(|f| f.draining = true, Error::Disabled);
    denied(|f| f.available = false, Error::Disabled);
    denied(|f| f.free_threads = 1, Error::Capacity);
    denied(|f| f.free_bytes = 500, Error::Capacity);
    denied(|f| f.free_disk = 700, Error::Capacity);
    denied(|f| f.free_devices = vec!["card-10".into()], Error::Capacity);
    host.facts = original;
    let mut expired = req.clone();
    expired.expires = host.facts.now;
    assert_eq!(host.start(&journal, &expired), Err(Error::Expired));
    let mut invalid = req.clone();
    invalid.memory_bytes = 0;
    assert_eq!(host.start(&journal, &invalid), Err(Error::Invalid));
    fs::write(&req.entry, b"changed").unwrap();
    assert_eq!(host.start(&journal, &req), Err(Error::Pin));
    assert_eq!(committed(host.dir.path(), req.key), Ok(None));
    assert_eq!(host.creates.get(), 0);

    fs::write(&req.entry, ENTRY).unwrap();
    let rival = Journal::open(host.dir.path(), req.machine).unwrap();
    let running = host.start(&journal, &req).unwrap();
    assert_eq!(host.saved(req.key), running);
    let other = Request {
        key: id(b"other"),
        ..req
    };
    assert_eq!(host.start(&rival, &other), Err(Error::Capacity));
    assert_eq!(host.creates.get(), 1);
}

#[test]
fn cpu_without_device() {
    let (mut host, journal, mut req) = fixture();
    req.resource = Resource::Cpu;
    host.facts.free_devices.clear();
    host.facts.free_bytes = req.memory_bytes;
    let running = host.start(&journal, &req).unwrap();
    assert_eq!(running.state, State::Running);
    assert_eq!(running.request.resource, Resource::Cpu);
    assert_eq!(running.lease, Some(req.key));
    assert_eq!(host.saved(req.key), running);
    let other = Request {
        key: id(b"second"),
        ..req.clone()
    };
    assert_eq!(host.start(&journal, &other), Err(Error::Capacity));
    host.probe = Ok(Probe::EmptyClean);
    let closed = journal.status(req.key, &host).unwrap().unwrap();
    assert_eq!(closed.state, State::Closed);
    assert_eq!(closed.lease, None);
    assert_eq!(host.start(&journal, &other).unwrap().lease, Some(other.key));
    assert_eq!(host.creates.get(), 2);
}

#[test]
fn uncertain_and_stopping_hold_the_lease_until_clean() {
    let (mut host, journal, req) = fixture();
    host.fail = true;
    assert_eq!(host.start(&journal, &req), Err(Error::Uncertain));
    drop(journal);
    let journal = Journal::open(host.dir.path(), req.machine).unwrap();
    let other = Request {
        key: id(b"other"),
        ..req.clone()
    };
    host.probe = Ok(Probe::Unknown);
    assert_eq!(journal.status(req.key, &host), Err(Error::Uncertain));
    let saved = host.saved(req.key);
    assert_eq!(saved.state, State::Uncertain);
    assert_eq!(saved.lease, Some(req.key));
    assert_eq!(host.start(&journal, &req), Ok(saved));
    assert_eq!(host.start(&journal, &other), Err(Error::Capacity));
    assert_eq!(host.creates.get(), 1);

    host.probe = Ok(Probe::Running);
    assert_eq!(
        journal.status(req.key, &host).unwrap().unwrap().state,
        State::Running
    );
    let stop = host.sign(STOP, &req);
    assert_eq!(
        journal.stop(&req, &stop, &host, &host),
        Err(Error::Uncertain)
    );
    assert_eq!(host.stops.get(), 1);
    host.probe = Err(Error::Io);
    assert_eq!(journal.status(req.key, &host), Err(Error::Uncertain));
    assert_eq!(host.saved(req.key).state, State::Stopping);
    host.probe = Ok(Probe::Running);
    assert_eq!(
        journal.status(req.key, &host).unwrap().unwrap().state,
        State::Stopping
    );
    assert_eq!(host.start(&journal, &other), Err(Error::Capacity));
    host.probe = Ok(Probe::EmptyClean);
    let closed = journal.status(req.key, &host).unwrap().unwrap();
    assert_eq!(closed.state, State::Closed);
    assert_eq!(closed.lease, None);
    assert_eq!(host.start(&journal, &req), Err(Error::Closed));
    host.fail = false;
    assert_eq!(host.start(&journal, &other).unwrap().state, State::Running);
}

#[test]
fn a_lost_or_corrupt_snapshot_never_means_an_empty_journal() {
    let (host, journal, req) = fixture();
    host.start(&journal, &req).unwrap();
    let dir = host.dir.path();
    assert_eq!(
        Journal::open(dir, MachineId::of(&[b"other"])).unwrap_err(),
        Error::Authority
    );
    assert_eq!(Journal::init(dir, req.machine).unwrap_err(), Error::Io);
    let path = dir.join("jobs");
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    assert_eq!(Journal::open(dir, req.machine).unwrap_err(), Error::Io);
    assert_eq!(host.start(&journal, &req), Err(Error::Io));
    fs::remove_file(path).unwrap();
    assert_eq!(Journal::open(dir, req.machine).unwrap_err(), Error::Io);
    assert_eq!(committed(dir, req.key), Err(Error::Io));
    assert_eq!(Journal::init(dir, req.machine).unwrap_err(), Error::Io);
    assert_eq!(host.creates.get(), 1);
}
