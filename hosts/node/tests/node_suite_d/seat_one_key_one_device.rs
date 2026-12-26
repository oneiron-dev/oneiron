//! The journal of a machine's jobs: one signed request has one unit and one lease, whatever is asked again.

#[path = "../journal/mod.rs"]
mod journal;

use core_machine::MachineId;
use core_rows::scope::Moment;
use host_node::outside::job_journal::*;
use journal::{ENTRY, Host, id};
use std::fs;

fn fresh() -> (Host, Journal) {
    let (mut host, journal) = Host::new(None);
    host.facts.free_disk = 701;
    (host, journal)
}

fn device() -> Resource {
    Resource::WholeDevice("card-1".into())
}

/// A request told again, also after a restart, is the unit that runs; another request under its key is refused.
#[test]
fn restart_reuses_unit() {
    let (host, journal) = fresh();
    let request = host.request("job", device(), 701);
    let first = host.start(&journal, &request).unwrap();
    assert_eq!(
        (&first.state, first.lease),
        (&State::Running, Some(request.key))
    );
    drop(journal);
    let journal = Journal::open(host.dir.path(), request.machine).unwrap();
    assert_eq!(host.saved(request.key).as_ref(), Some(&first));
    assert_eq!(host.start(&journal, &request).as_ref(), Ok(&first));
    let mut changed = request.clone();
    changed.args.reverse();
    let forged = journal.start(&changed, &host.sign(START, &request), &host, &host);
    assert_eq!(
        (forged, host.start(&journal, &changed)),
        (Err(Error::Authority), Err(Error::Conflict))
    );
    assert_eq!(
        (host.saved(request.key), host.created.borrow().len()),
        (Some(first), 1)
    );
}

/// A stop that comes before its start closes the key for good, and needs a signature of its own.
#[test]
fn stop_before_start() {
    let (mut host, journal) = fresh();
    let request = host.request("cancelled", device(), 701);
    let start = journal.stop(&request, &host.sign(START, &request), &host, &host);
    assert_eq!(
        (start, host.saved(request.key)),
        (Err(Error::Authority), None)
    );
    let stop = host.sign(STOP, &request);
    let closed = journal.stop(&request, &stop, &host, &host).unwrap();
    assert_eq!((&closed.state, closed.lease), (&State::Closed, None));
    drop(journal);
    let journal = Journal::open(host.dir.path(), request.machine).unwrap();
    assert_eq!(host.start(&journal, &request), Err(Error::Closed));
    (host.facts.now, host.facts.enabled) = (request.cutoff, false);
    assert_eq!(journal.stop(&request, &stop, &host, &host), Ok(closed));
    assert_eq!((host.stops.get(), host.created.borrow().len()), (0, 0));
}

/// Whatever stands against a start refuses it before anything is written, for its own reason; one device and one share of
/// the memory are leased once, until the unit has ended.
#[test]
fn lease_before_manager() {
    let (mut host, journal) = fresh();
    let request = host.request("job", device(), 701);
    let facts = host.facts.clone();
    let changes: [(fn(&mut Facts), Error); 14] = [
        (|f| f.issuer = MachineId::of(&[b"other"]), Error::Authority),
        (|f| f.machine = MachineId::of(&[b"other"]), Error::Authority),
        (|f| f.generation += 1, Error::Authority),
        (|f| f.starter = id("other"), Error::Authority),
        (|f| f.now = Moment(99), Error::Expired),
        (|f| f.now = Moment(400), Error::Expired),
        (|f| f.enabled = false, Error::Disabled),
        (|f| f.paused = true, Error::Disabled),
        (|f| f.draining = true, Error::Disabled),
        (|f| f.available = false, Error::Disabled),
        (|f| f.free_threads = 1, Error::Capacity),
        (|f| f.free_bytes = 500, Error::Capacity),
        (|f| f.free_disk = 700, Error::Capacity),
        (|f| f.free_devices = vec!["card-10".into()], Error::Capacity),
    ];
    for (nth, (change, why)) in changes.into_iter().enumerate() {
        host.facts = facts.clone();
        change(&mut host.facts);
        assert_eq!(
            (host.start(&journal, &request), host.saved(request.key)),
            (Err(why), None),
            "{nth}"
        );
    }
    host.facts = facts;
    let other = host.keys.generate();
    let signer = std::mem::replace(&mut host.facts.signer, host.keys.public(&other).unwrap());
    assert_eq!(host.start(&journal, &request), Err(Error::Authority));
    host.facts.signer = signer;
    for (bad, why) in [
        (
            Request {
                expires: Moment(100),
                ..request.clone()
            },
            Error::Expired,
        ),
        (
            Request {
                memory_bytes: 0,
                ..request.clone()
            },
            Error::Invalid,
        ),
    ] {
        assert_eq!(host.start(&journal, &bad), Err(why));
    }
    fs::write(&request.entry, "changed").unwrap();
    assert_eq!(
        (host.start(&journal, &request), host.created.borrow().len()),
        (Err(Error::Pin), 0)
    );
    fs::write(&request.entry, ENTRY).unwrap();

    for resource in [device(), Resource::Cpu] {
        let (mut host, journal) = fresh();
        host.facts.free_bytes = 501;
        let [first, second] = ["one", "two"].map(|key| host.request(key, resource.clone(), 701));
        let rival = Journal::open(host.dir.path(), first.machine).unwrap();
        assert_eq!(host.start(&journal, &first).unwrap().lease, Some(first.key));
        assert_eq!(host.start(&rival, &second), Err(Error::Capacity));
        host.unit = Probe::EmptyClean;
        let closed = journal.status(first.key, &host).unwrap().unwrap();
        assert_eq!((closed.state, closed.lease), (State::Closed, None));
        assert_eq!(host.start(&rival, &second).unwrap().lease, Some(second.key));
    }
}

/// A snapshot that is damaged or gone is an error for every reader, and never an empty journal.
#[test]
fn a_lost_or_corrupt_snapshot_never_means_an_empty_journal() {
    let (host, journal) = fresh();
    let request = host.request("job", device(), 701);
    host.start(&journal, &request).unwrap();
    let (dir, machine) = (host.dir.path(), request.machine);
    assert_eq!(
        Journal::open(dir, MachineId::of(&[b"other"])).unwrap_err(),
        Error::Authority
    );
    let file = dir.join("jobs");
    let mut bytes = fs::read(&file).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    for gone in [false, true] {
        if gone {
            fs::remove_file(&file).unwrap();
        } else {
            fs::write(&file, &bytes).unwrap();
        }
        assert_eq!(Journal::open(dir, machine).unwrap_err(), Error::Io);
        assert_eq!(Journal::init(dir, machine).unwrap_err(), Error::Io);
        assert_eq!(
            (host.start(&journal, &request), committed(dir, request.key)),
            (Err(Error::Io), Err(Error::Io))
        );
    }
}
