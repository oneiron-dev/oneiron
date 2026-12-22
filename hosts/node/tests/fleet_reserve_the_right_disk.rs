//! Bytes are promised once, on the volume that takes them. The storage reads, the placing loop and the journal of the
//! machine that starts the payload judge with one plan.

#[path = "journal/mod.rs"]
mod journal;
#[path = "../../../packs/pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;

use core_base::Id;
use core_machine::MachineId;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use host_node::outside::job_journal::volume::{START_ON_VOLUME, Selection, Volumes};
use host_node::outside::job_journal::{
    Error, Journal, Probe as Unit, Record, Request as Job, Resource, State,
};
use journal::Host;
use laboratory::{Rig, id, order, pin, world};
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::disk::{self, *};
use pack_gpu_jobs::fleet::snapshot::{Disk, Mount, Probe, Reading};
use pack_gpu_jobs::fleet::{self, INVENTORY, REPORT, Snapshot};
use pack_gpu_jobs::forms::{Request, WorkloadPin};
use pack_gpu_jobs::words::{self, DISK_SHORT, DISK_UNKNOWN};
use proofs_host::{decode, done, refused};
use std::path::{Path, PathBuf};

const MIB: u64 = 1024 * 1024;
const ON_FAST: Name = Name::new("gpu.require.disk.fast");

/// A place as its machine measures it: `free` of 1000 MiB, of which 100 are kept.
fn probe(name: &str, role: Name, volume: &str, free: u64) -> Probe {
    let (id, volume) = (id(name), id(volume));
    let (lane, floor, booked, quota) = (world(), 0, 0, None);
    let (total, used, folders) = (1_000, 1_000 - free, Vec::new());
    Probe {
        mount: Mount {
            id,
            role,
            volume,
            lane,
            floor,
            booked,
            quota,
        },
        elapsed_ms: 1,
        result: Some(Reading {
            total,
            free,
            used,
            folders,
        }),
    }
}

/// A node whose scalar says `free` MiB, and which knows disks by name.
fn rig(free: u64) -> Rig {
    let mut rig = Rig::open();
    rig.home
        .put_setting(fleet::DEFAULT_RESERVE_MIB, Value::Int(100));
    rig.scope.tell(rig.node_id, |facts| {
        facts.bounds.push(disk::BOUND);
        facts.disk_free_mib = free;
    });
    rig.serve_node();
    rig
}

/// The node measures its places, and its report is published at home.
fn measure(rig: &mut Rig, probes: Vec<Probe>) -> Snapshot {
    let runs: Vec<Id> = rig.scope.known().runs.keys().map(|(_, key)| *key).collect();
    let mut sample = rig.sample(&runs);
    sample.probes = probes;
    done(rig.node.as_this_machine(REPORT, &sample, world()), &REPORT);
    rig.publish();
    let page = (rig.node_id, 0_u32, 10_u32);
    let head: Option<Snapshot> = rig.home.owner(INVENTORY, &page, world());
    head.unwrap()
}

/// An order of `mib` on the disks it names, in their order; naming none, on the scalar.
fn ordered(rig: &mut Rig, mib: u64, disks: &[Name]) -> Id {
    let request = Request {
        disk_mib: mib,
        ..Request::default()
    };
    let pin = WorkloadPin {
        request,
        require: disks.to_vec(),
        ..pin("")
    };
    order(&mut rig.home, &pin, world(), |_| ())
}

fn placed(rig: &mut Rig) -> Vec<Id> {
    rig.place()
        .placed
        .into_iter()
        .map(|(order, ..)| order)
        .collect()
}

/// Both reads: the check answers the plan of the fit when it fits, and refuses with its word otherwise.
fn fit(rig: &mut Rig, mib: u64, places: &[Spot], booking: bool, at: Place) -> Plan {
    let ask = Ask {
        machine: rig.node_id,
        bytes: mib * MIB,
        places: places.to_vec(),
        booking,
    };
    let plan: Plan = rig.home.owner(disk::FIT, &ask, at);
    let check = rig.home.owner_answer(disk::CHECK, &ask, at);
    match plan.verdict().word() {
        None => assert_eq!(decode::<Plan>(&done(check, &disk::CHECK).0), plan),
        Some(word) => assert_eq!(refused(check).word, word),
    }
    plan
}

/// The keys that hold a lease in the ledger, with the bytes of each and the volume its row is of.
fn leases(rig: &mut Rig) -> Vec<(Id, u64, Id, Lease)> {
    let rows = rig.home.rows_and_reopen().into_iter();
    let ledger = rows.filter(|(key, _)| key.table == disk::LEASE);
    let of_volume = ledger.flat_map(|(key, row)| {
        let volume = Id::from_stored(&key.key[key.key.len() - 33..]).unwrap();
        let placed = row.read_in_form::<Leases>().unwrap().leases.into_iter();
        placed.map(move |placed| {
            (
                placed.lease.key,
                placed.lease.bytes / MIB,
                volume,
                placed.lease,
            )
        })
    });
    of_volume.collect()
}

/// Fast, scratch, then cold, whatever order they are mapped in, each with what it holds above its reserve; a job's default
/// is the scratch. A machine without a fresh sample, and a disk that does not answer, are not full ones.
#[test]
fn storage_fits_in_order() {
    let rig = &mut rig(400);
    let silent = Verdict::NoAnswer(Why::NoSample);
    assert_eq!(fit(rig, 1, &[], false, world()).verdict(), silent);
    let (scalar, named) = (ordered(rig, 10, &[]), ordered(rig, 10, &[disk::BOUND]));
    assert_eq!(placed(rig), [scalar]);
    assert_eq!(rig.why(named), [DISK_UNKNOWN]);

    let mapped = |scratch: u64| {
        let mut foreign = probe("foreign", FAST, "x", 1_000);
        foreign.mount.lane = Place::whole_world(id("another lane"));
        let scratch = probe("scratch", SCRATCH, "s", scratch);
        vec![
            probe("cold", COLD, "c", 900),
            foreign,
            scratch,
            probe("fast", FAST, "f", 160),
        ]
    };
    let map = measure(rig, mapped(400));
    // The scalar's 10 MiB went to the scratch.
    for (mib, name) in [
        (60, "fast"),
        (61, "scratch"),
        (290, "scratch"),
        (291, "cold"),
    ] {
        let plan = fit(rig, mib, &[], false, world());
        assert_eq!(plan.first().unwrap().place, Some(id(name)), "{mib} MiB");
        assert_eq!(plan.generation, Some(Generation::of(&map.stamp)));
    }
    let full = fit(rig, 801, &[], false, world());
    let rooms = [60, 290, 800].map(|mib| Some(mib * MIB));
    assert!(
        full.candidates
            .iter()
            .map(|candidate| candidate.room)
            .eq(rooms)
    );
    assert_eq!((full.verdict(), full.first), (Verdict::NoRoom, None));
    let listed = [Spot::Place(id("cold")), Spot::Role(FAST)];
    assert_eq!(fit(rig, 60, &listed, false, world()).first, Some(0));
    let elsewhere = Place::whole_world(id("nobody's lane"));
    assert_eq!(fit(rig, 1, &[], false, elsewhere).verdict(), silent);

    assert_eq!(fit(rig, 291, &[], true, world()).verdict(), Verdict::NoRoom);
    let fast = [Spot::Role(FAST)];
    assert_eq!(fit(rig, 60, &fast, true, world()).first, Some(0));
    // On another disk, too, a job needs a scratch that holds its own reserve.
    measure(rig, mapped(109));
    let vetoed = fit(rig, 60, &fast, true, world());
    assert_eq!(
        (vetoed.first, vetoed.scratch),
        (None, Some(Verdict::NoRoom))
    );
    assert_eq!(fit(rig, 60, &fast, false, world()).first, Some(0));

    let mut late = mapped(400);
    late[0].elapsed_ms = 60_000;
    measure(rig, late);
    let unsure = fit(rig, 500, &[], false, world());
    assert_eq!(unsure.verdict(), Verdict::NoAnswer(Why::NotMeasured));
    rig.later(60_000);
    let old = fit(rig, 1, &[], false, world());
    assert_eq!(old.verdict(), Verdict::NoAnswer(Why::Stale));
}

/// The disks of a machine beside its journal: the map it measures at each probe, and where its places are mounted.
struct Disks {
    host: Host,
    map: Result<Snapshot, Error>,
    mounts: PathBuf,
    emptied: bool,
}

impl Volumes for Disks {
    fn probe(&self) -> Result<Snapshot, Error> {
        self.host.assert_locked();
        self.map.clone()
    }
    fn root(&self, place: Id) -> Result<PathBuf, Error> {
        Ok(self.mounts.join(place.to_hex()))
    }
    fn is_empty(&self, folder: &Path) -> Result<bool, Error> {
        assert!(folder.starts_with(&self.mounts));
        Ok(self.emptied)
    }
}

impl Disks {
    fn of(map: Snapshot) -> (Disks, Journal) {
        let (host, journal) = Host::new(Some(MachineId(map.stamp.machine)));
        let (map, mounts, emptied) = (Ok(map), "/disks".into(), false);
        (
            Disks {
                host,
                map,
                mounts,
                emptied,
            },
            journal,
        )
    }

    fn map(&mut self) -> &mut Snapshot {
        self.map.as_mut().unwrap()
    }

    fn job(&self, key: Id, mib: u64) -> Job {
        Job {
            key,
            ..self.host.request("", Resource::Cpu, mib * MIB)
        }
    }

    fn start(&self, journal: &Journal, job: &Job, on: Selection) -> Result<Record, Error> {
        let signature = self.host.sign(START_ON_VOLUME, &(job, on.clone()));
        journal.start_on(job, &on, &signature, &self.host, self, &self.host)
    }

    fn status(&self, journal: &Journal, job: &Job) -> Result<Record, Error> {
        journal
            .status_on(job.key, &self.host, self)
            .map(Option::unwrap)
    }
}

fn on(place: &str, volume: &str) -> Selection {
    Selection {
        place: id(place),
        volume: id(volume),
    }
}

/// Two places of one volume share its bytes: at home from the placing until the machine is seen without the job and its
/// folder, in the machine's journal until the folder is empty.
#[test]
fn same_volume_leases() {
    let mapped = || {
        vec![
            probe("fast", FAST, "v", 500),
            probe("scratch", SCRATCH, "v", 500),
        ]
    };
    let rig = &mut rig(400);
    let map = measure(rig, mapped());
    let first = ordered(rig, 300, &[ON_FAST]);
    let waiting = [ordered(rig, 300, &[disk::BOUND]), ordered(rig, 200, &[])];
    let third = ordered(rig, 100, &[ON_FAST]);
    assert_eq!(placed(rig), [first, third]);
    for order in waiting {
        assert_eq!(rig.why(order), [DISK_SHORT]);
    }
    let (first_key, third_key) = (rig.key(first, 1), rig.key(third, 1));
    let held = leases(rig);
    for ((key, mib, volume, lease), expected) in
        held.iter().zip([(first_key, 300), (third_key, 100)])
    {
        assert_eq!(((*key, *mib), *volume), (expected, id("v")));
        assert_eq!((lease.place, lease.volume), (id("fast"), id("v")));
        assert_eq!(lease.generation, Generation::of(&map.stamp));
    }
    let scratch = [Spot::Place(id("scratch"))];
    assert_eq!(
        fit(rig, 1, &scratch, false, world()).verdict(),
        Verdict::NoRoom
    );
    assert!(placed(rig).is_empty());

    rig.serve_node();
    let launches = std::mem::take(&mut rig.scope.known().launches);
    let launch = launches
        .iter()
        .find(|launch| launch.key == first_key)
        .unwrap();
    let selected = Selection::of(&launch.require).unwrap();
    assert_eq!(selected, on("fast", "v"));
    let (mut disks, journal) = Disks::of(measure(rig, mapped()));
    let job = disks.job(first_key, launch.request.disk_mib);
    let lease = disks
        .start(&journal, &job, selected)
        .unwrap()
        .volume
        .unwrap();
    assert_eq!(lease.lease, held[0].3);
    let rival = disks.job(id("rival"), 101);
    let by_scratch = || on("scratch", "v");
    assert_eq!(
        disks.start(&journal, &rival, by_scratch()),
        Err(Error::Capacity)
    );
    disks.host.unit = Unit::EmptyClean;
    let closed = disks.status(&journal, &job).unwrap();
    assert_eq!((closed.state, closed.volume), (State::Closed, Some(lease)));
    assert_eq!(
        disks.start(&journal, &rival, by_scratch()),
        Err(Error::Capacity)
    );
    disks.emptied = true;
    assert_eq!(disks.status(&journal, &job).unwrap().volume, None);
    assert!(disks.start(&journal, &rival, by_scratch()).is_ok());

    rig.scope
        .end(rig.node_id, first_key, words::EXITED, Some(0), 5);
    for _ in 0..3 {
        rig.serve_node();
    }
    assert!(
        !rig.scope
            .known()
            .runs
            .contains_key(&(rig.node_id, first_key))
    );
    assert!(placed(rig).is_empty());
    let mut left = mapped();
    for place in &mut left {
        place.result.as_mut().unwrap().free = 200;
    }
    left[0].result.as_mut().unwrap().folders = vec![(first_key, 300)];
    measure(rig, left);
    assert!(placed(rig).is_empty());
    measure(rig, mapped());
    assert_eq!(placed(rig), [waiting[0]]);
    let held: Vec<Id> = leases(rig).into_iter().map(|(key, ..)| key).collect();
    assert_eq!(held, [third_key, rig.key(waiting[0], 1)]);
}

/// After a restart the lease is of the map of now, and no second unit starts; a map of before answers nothing, and a place
/// that came back as another disk is neither looked at nor freed.
#[test]
fn a_restarted_host_addresses_the_map_of_now() {
    let mut map = laboratory::snapshot(None, None);
    let places = [("fast", FAST, 400), ("scratch", SCRATCH, 300)].map(|(name, role, free)| {
        let Probe { mount, result, .. } = probe(name, role, name, free);
        let state = fleet::snapshot::State::Known(result.unwrap(), false);
        Disk {
            mount,
            reserve: 100,
            at: Moment(1_000),
            age_ms: 0,
            state,
        }
    });
    map.places = places.into();
    let (mut disks, journal) = Disks::of(map);
    let job = disks.job(id("job"), 300);
    let fast = || on("fast", "fast");
    let first = disks.start(&journal, &job, fast()).unwrap();
    let before = disks.map().clone();
    drop(journal);
    disks.map().stamp.boot = 2;
    disks.mounts = "/disks-after-the-boot".into();
    let journal = Journal::open(disks.host.dir.path(), job.machine).unwrap();
    let again = disks.start(&journal, &job, fast()).unwrap();
    let lease = again.volume.as_ref().unwrap();
    assert_eq!(lease.lease.generation, Generation::of(&disks.map().stamp));
    assert!(lease.root.starts_with(&disks.mounts) && again.volume != first.volume);
    assert_eq!(disks.status(&journal, &job).as_ref(), Ok(&again));
    assert_eq!(disks.host.created.borrow().len(), 1);

    let now = std::mem::replace(&mut disks.map, Ok(before));
    let late = disks.job(id("late"), 1);
    for refused in [
        disks.start(&journal, &job, fast()),
        disks.start(&journal, &late, on("scratch", "scratch")),
        disks.status(&journal, &job),
    ] {
        assert_eq!(refused, Err(Error::NoAnswer));
    }
    disks.map = now;
    (disks.host.unit, disks.emptied) = (Unit::EmptyClean, true);
    disks.map().places[0].mount.volume = id("another");
    assert_eq!(disks.status(&journal, &job), Err(Error::Moved));
    let closed = disks.host.saved(job.key).unwrap();
    assert_eq!((closed.state, closed.volume), (State::Closed, again.volume));
    disks.map().places[0].mount.volume = id("fast");
    assert_eq!(disks.status(&journal, &job).unwrap().volume, None);
}
