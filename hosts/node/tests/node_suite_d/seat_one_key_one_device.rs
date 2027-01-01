//! The journal of a machine's jobs: one signed request has one unit and one lease, whatever is asked again.

use crate::journal::{ENTRY, Host, id};
use core_machine::MachineId;
use core_rows::scope::Moment;
use host_node::outside::job_journal::*;
use std::fs;

fn job(name: &str) -> (Host, Journal, Request) {
    let (mut host, journal) = Host::new(None);
    host.facts.free_disk = 701;
    let request = host.request(name, device(), 701);
    (host, journal, request)
}

fn device() -> Resource {
    Resource::WholeDevice("card-1".into())
}

#[test]
fn restart_reuses_unit() {
    let (host, journal, request) = job("job");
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

#[test]
fn stop_before_start() {
    let (mut host, journal, request) = job("cancelled");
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

#[test]
fn lease_before_manager() {
    let (mut host, journal, request) = job("job");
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
    let mut expired = request.clone();
    expired.expires = Moment(100);
    let mut empty = request.clone();
    empty.memory_bytes = 0;
    for (bad, why) in [(expired, Error::Expired), (empty, Error::Invalid)] {
        assert_eq!(host.start(&journal, &bad), Err(why));
        assert!(host.saved(request.key).is_none());
    }
    fs::write(&request.entry, "changed").unwrap();
    assert_eq!(
        (host.start(&journal, &request), host.created.borrow().len()),
        (Err(Error::Pin), 0)
    );
    fs::write(&request.entry, ENTRY).unwrap();

    // With all other resources abundant, each lease must still exclude a rival.
    for (resource, threads, bytes, disk) in [
        (device(), 8, 501, 701),
        (Resource::Cpu, 8, 501, 701),
        (device(), 8, 2_048, 1_402),
        (Resource::Cpu, 2, 2_048, 1_402),
        (Resource::Cpu, 8, 501, 1_402),
        (Resource::Cpu, 8, 2_048, 701),
    ] {
        let (mut host, journal) = Host::new(None);
        host.facts.free_threads = threads;
        host.facts.free_bytes = bytes;
        host.facts.free_disk = disk;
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

#[test]
fn a_lost_or_corrupt_snapshot_never_means_an_empty_journal() {
    let (host, journal, request) = job("job");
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
