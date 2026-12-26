//! Bytes are promised once, on the volume that takes them. The storage reads, the placing loop and the journal of the
//! machine that starts the payload judge with one plan.

#[path = "../journal/mod.rs"]
mod journal;
#[path = "../../../../packs/pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;

use core_base::Id;
use core_grant::Reach;
use core_machine::MachineId;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_node::outside::job_journal::volume::{START_ON_VOLUME, Selection, Volumes};
use host_node::outside::job_journal::{
    Error, Journal, Probe as Unit, Record, Request as Job, Resource, State,
};
use journal::Host;
use laboratory::{Rig, bytes, cancel, facet, id, order, pin, reasons, world};
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::disk::{self, *};
use pack_gpu_jobs::fleet::snapshot::{Disk, Mount, Probe, Reading};
use pack_gpu_jobs::fleet::{self, INVENTORY, REPORT, Snapshot};
use pack_gpu_jobs::forms::{
    AttemptPhase, AttemptRef, AttemptRow, OrderState, PassReport, Request, ScopeState, WorkloadPin,
};
use pack_gpu_jobs::words::{self, DISK_SHORT, DISK_UNKNOWN};
use pack_gpu_jobs::{jobs, keys, kinds, verbs};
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
    ordered_at(rig, world(), mib, disks)
}

fn ordered_at(rig: &mut Rig, at: Place, mib: u64, disks: &[Name]) -> Id {
    let request = Request {
        disk_mib: mib,
        ..Request::default()
    };
    let pin = WorkloadPin {
        request,
        require: disks.to_vec(),
        ..pin("")
    };
    order(&mut rig.home, &pin, at, |_| ())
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

/// What the launch of an order of the whole world selects.
fn on(place: &str, volume: &str) -> Selection {
    Selection {
        place: id(place),
        volume: id(volume),
        lane: Some(world()),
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

/// A fast disk with `free` MiB, and beside it a scratch that has its reserve and nothing above it.
fn fast_and_scratch(free: u64) -> Vec<Probe> {
    vec![
        probe("fast", FAST, "fast", free),
        probe("scratch", SCRATCH, "scratch", 100),
    ]
}

/// How long home has to take a placement of its own: as long as an offer stays fresh.
const WINDOW_MS: u64 = 60_000;

/// Home serves as well, and it is home that knows disks by name. No tick runs its two loops.
fn rig_at_home() -> Rig {
    let mut rig = Rig::open();
    let (period_ms, first) = (WINDOW_MS / 2, Some(Moment(1 << 50)));
    let by_hand = Trigger::Every { period_ms, first }.to_value();
    for (key, value) in [
        (fleet::DEFAULT_RESERVE_MIB, Value::Int(100)),
        (keys::LOOP_PLACE_EVERY, by_hand.clone()),
        (keys::LOOP_SERVE_EVERY, by_hand),
    ] {
        rig.home.put_setting(key, value);
    }
    let home = rig.home.this_machine();
    rig.home.give(home, None, &[REPORT], Reach::Vault);
    rig.scope.tell(rig.home_id, |facts| {
        facts.bounds.push(disk::BOUND);
        facts.disk_free_mib = 0;
    });
    serve_home(&mut rig);
    rig
}

fn serve_home(rig: &mut Rig) {
    let _: PassReport = rig.home.owner(jobs::LOOP_SERVE, &(), world());
}

/// Home measures its places as the machine it is, and publishes its own report.
fn measure_home(rig: &mut Rig, probes: Vec<Probe>) {
    let mut runs = rig.scope.known().runs.clone();
    runs.retain(|_, state| matches!(state, ScopeState::Running { .. }));
    let runs: Vec<Id> = runs.into_keys().map(|(_, key)| key).collect();
    let mut sample = rig.sample(&runs);
    (sample.stamp.machine, sample.probes) = (rig.home_id, probes);
    let reported = rig.home.as_the_machine(REPORT, &sample, world());
    done(reported, &REPORT);
    rig.publish();
    let page = (rig.home_id, 0_u32, 10_u32);
    let head: Option<Snapshot> = rig.home.owner(INVENTORY, &page, world());
    assert_eq!(head.unwrap().stamp, sample.stamp);
}

fn why_at_home(rig: &mut Rig, order: Id) -> Vec<Name> {
    let reasons = reasons(&rig.seen(order).state.state, rig.home_id);
    reasons.into_iter().map(|(word, _)| word).collect()
}

fn held(rig: &mut Rig) -> Vec<Id> {
    leases(rig).into_iter().map(|(key, ..)| key).collect()
}

/// The attempt under `key` as it is stored, with the machine that wrote it.
fn stored(rig: &mut Rig, key: Id) -> (Id, AttemptRow) {
    let rows = rig.home.rows_and_reopen().into_iter();
    let attempts = rows.filter(|(row, _)| row.table == kinds::ATTEMPT);
    let mut written = attempts.map(|(_, row)| {
        let attempt: AttemptRow = row.read_in_form().unwrap();
        (row.stamp.machine, attempt)
    });
    written.find(|(_, attempt)| attempt.key == key).unwrap()
}

/// Home places an order on all that its fast disk has above the reserve, and is to serve it too. The order, and the key
/// of its attempt.
fn placed_at_home() -> (Rig, Id, Id) {
    let mut rig = rig_at_home();
    measure_home(&mut rig, fast_and_scratch(400));
    let order = ordered(&mut rig, 300, &[ON_FAST]);
    assert_eq!(placed(&mut rig), [order]);
    let key = rig.key(order, 1);
    (rig, order, key)
}

/// The scope at home took the key, and the row of the attempt never came: the start window passed, and the placing loop
/// wrote the attempt unconfirmed, with no launch behind it.
fn unconfirmed_at_home() -> (Rig, Id, Id) {
    let (mut rig, order, key) = placed_at_home();
    let running = ScopeState::Running { cutoff_at: None };
    rig.scope.known().runs.insert((rig.home_id, key), running);
    rig.later(WINDOW_MS + 1);
    assert!(placed(&mut rig).is_empty());
    let attempt = rig.seen(order).attempts[0].1.clone();
    assert_eq!(attempt.phase, AttemptPhase::Unconfirmed);
    assert!(attempt.launch_not_asked && attempt.end.is_none());
    (rig, order, key)
}

/// Home ended the attempt under `key` on no word of its scope. The bytes are nobody else's until an offer and a sample
/// from after that end both show nothing of the key.
fn stands_until_proved(rig: &mut Rig, key: Id) {
    let (writer, attempt) = stored(rig, key);
    assert_eq!((writer, attempt.phase), (rig.home_id, AttemptPhase::Ended));
    assert!(attempt.launch_not_asked && !attempt.scope_not_known);
    assert_eq!(held(rig), [key], "nothing was asked or measured since");

    let next = ordered(rig, 100, &[ON_FAST]);
    let still_held = |rig: &mut Rig, probes: Vec<Probe>, why: &str| {
        serve_home(rig);
        measure_home(rig, probes);
        assert!(placed(rig).is_empty(), "{why}");
        assert_eq!(why_at_home(rig, next), [DISK_SHORT], "{why}");
        assert_eq!(held(rig), [key], "{why}");
    };
    still_held(rig, fast_and_scratch(400), "the scope runs the key");
    rig.scope.end(rig.home_id, key, words::EXITED, Some(0), 5);
    still_held(rig, fast_and_scratch(400), "the scope keeps its payload");
    rig.scope.known().runs.clear();
    let mut left = fast_and_scratch(399);
    left[0].result.as_mut().unwrap().folders = vec![(key, 1)];
    still_held(rig, left, "its folder is on the disk");
    measure_home(rig, fast_and_scratch(400));
    assert_eq!(placed(rig), [next]);
    let next_key = rig.key(next, 1);
    assert_eq!(held(rig), [next_key]);
}

/// Where home serves too, its machine writes the end of a cancel: that is no word on what its scope runs or keeps.
#[test]
fn a_cancel_at_home_frees_no_lease_by_itself() {
    let (mut rig, order, key) = unconfirmed_at_home();
    cancel(&mut rig.home, order);
    assert!(placed(&mut rig).is_empty());
    assert_eq!(rig.seen(order).state.state, OrderState::Cancelled);
    stands_until_proved(&mut rig, key);
}

/// So it is with the end that the Owner writes there.
#[test]
fn a_write_off_at_home_frees_no_lease_by_itself() {
    let (mut rig, order, key) = unconfirmed_at_home();
    // For as long as the Owner has to wait, the scope cannot tell what became of the key.
    rig.scope.known().refuses.insert("look_up");
    rig.later(3_600_000);
    let attempt = AttemptRef { order, n: 1 };
    let verb = verbs::ATTEMPT_WRITE_OFF;
    let written = rig.home.owner_answer(verb.clone(), &attempt, world());
    rig.home.done_or_confirmed(written, &verb);
    rig.scope.known().refuses.clear();
    let why = words::WRITTEN_OFF;
    assert_eq!(rig.seen(order).state.state, OrderState::GivenUp { why });
    stands_until_proved(&mut rig, key);
}

/// The disk fills up before home serves the attempt. Its scope does not know the key, and that word is proof enough:
/// the next pass places on the same bytes, with no newer offer and no newer sample.
#[test]
fn a_decline_at_home_frees_its_lease_at_once() {
    let (mut rig, _, key) = placed_at_home();
    measure_home(&mut rig, fast_and_scratch(399));
    serve_home(&mut rig);
    let (writer, attempt) = stored(&mut rig, key);
    assert_eq!(attempt.end.unwrap().cause, DISK_SHORT);
    assert_eq!((writer, attempt.scope_not_known), (rig.home_id, true));
    let next = ordered(&mut rig, 299, &[ON_FAST]);
    assert_eq!(placed(&mut rig), [next]);
    let next_key = rig.key(next, 1);
    assert_eq!(held(&mut rig), [next_key]);
    assert!(rig.scope.known().launches.is_empty());
}

/// A scope that cannot tell may hold the key after all: the attempt has no end, and its bytes are nobody else's until
/// the scope can tell again.
#[test]
fn a_decline_frees_nothing_while_the_scope_cannot_tell() {
    let (mut rig, order, key) = placed_at_home();
    measure_home(&mut rig, fast_and_scratch(399));
    rig.scope.known().refuses.insert("look_up");
    serve_home(&mut rig);
    assert!(rig.seen(order).attempts[0].1.end.is_none());
    let next = ordered(&mut rig, 299, &[ON_FAST]);
    assert!(placed(&mut rig).is_empty());
    assert_eq!(why_at_home(&mut rig, next), [DISK_SHORT]);
    assert_eq!(held(&mut rig), [key]);
    rig.scope.known().refuses.clear();
    serve_home(&mut rig);
    let (writer, attempt) = stored(&mut rig, key);
    assert_eq!((writer, attempt.scope_not_known), (rig.home_id, true));
    assert_eq!(placed(&mut rig), [next]);
    let next_key = rig.key(next, 1);
    assert_eq!(held(&mut rig), [next_key]);
}

/// The fast disk with the volume of its name, in the launch of an order at `lane`. `None`: a launch that does not say
/// whose it is.
fn on_fast(lane: Option<Place>) -> Selection {
    Selection {
        lane,
        ..on("fast", "fast")
    }
}

/// The fast disk and one scratch are the whole world's, and beside them p and q have a scratch of their own. An order
/// of p starts while the scratch of q is low or silent; its own and the world's still forbid it.
#[test]
fn a_start_is_judged_for_the_place_of_its_order() {
    let rig = &mut rig(0);
    let p = rig.home.start_project("p", world().world);
    let project = Axis::One(id("q"));
    let q = Place { project, ..world() };
    let scratch_of = |lane: Place, name: &str, free| {
        let mut own = probe(name, SCRATCH, name, free);
        own.mount.lane = lane;
        own
    };
    let low = scratch_of(q, "q", 99);
    let mut late = scratch_of(q, "q", 100);
    late.elapsed_ms = 60_000;
    for (mib, of_q, refused) in [(100, low, Error::Capacity), (101, late, Error::NoAnswer)] {
        let mut probes = fast_and_scratch(400);
        probes.extend([scratch_of(p, "p", 100), of_q]);
        let map = measure(rig, probes);
        let order = ordered_at(rig, p, mib, &[ON_FAST]);
        assert_eq!(placed(rig), [order], "the scratch of q is not its own");
        rig.serve_node();
        let launch = rig.scope.known().launches.last().cloned().unwrap();
        assert_eq!(launch.key, rig.key(order, 1));
        let of_p = Selection::of(&launch.require).unwrap();
        assert_eq!(of_p, on_fast(Some(p)));

        // For the whole world the scratch of q counts, and so it does for a launch that does not say whose it is: that
        // one is judged for the lane of the disk.
        let (mut disks, journal) = Disks::of(map);
        let job = disks.job(launch.key, mib);
        for lane in [None, Some(world())] {
            assert_eq!(disks.start(&journal, &job, on_fast(lane)), Err(refused));
        }
        for name in ["p", "scratch"] {
            let low = probe(name, SCRATCH, name, 99).result.unwrap();
            for (state, refused) in [
                (fleet::snapshot::State::Known(low, false), Error::Capacity),
                (fleet::snapshot::State::Timeout, Error::NoAnswer),
            ] {
                let measured = disks.map().clone();
                let mut places = disks.map().places.iter_mut();
                let own = places.find(|disk| disk.mount.id == id(name)).unwrap();
                own.state = state;
                let judged = disks.start(&journal, &job, of_p.clone());
                assert_eq!(judged, Err(refused), "{name}");
                disks.map = Ok(measured);
            }
        }
        assert!(disks.host.created.borrow().is_empty());
        let started = disks.start(&journal, &job, of_p).unwrap();
        assert_eq!(started.state, State::Running);
        assert_eq!(started.volume.unwrap().lease.place, id("fast"));
    }
}

/// Nobody can start a job for another place than the one signed for it. What was signed before the place was carried is
/// signed still.
#[test]
fn the_place_of_the_order_is_signed_with_the_start() {
    let (disks, journal) = Disks::of(measure(&mut rig(0), fast_and_scratch(400)));
    let (host, job) = (&disks.host, disks.job(id("job"), 1));
    let lanes = [None, Some(world()), Some(facet("p"))];
    for signed in lanes {
        let signature = host.sign(START_ON_VOLUME, &(&job, on_fast(signed)));
        for told in lanes.into_iter().filter(|told| *told != signed) {
            let forged = journal.start_on(&job, &on_fast(told), &signature, host, &disks, host);
            assert_eq!(forged, Err(Error::Authority), "{signed:?} as {told:?}");
        }
        let read: Selection = decode(&bytes(&on_fast(signed)));
        assert_eq!(read, on_fast(signed));
    }
    assert_eq!(bytes(&on_fast(None)), bytes(&(id("fast"), id("fast"))));
    assert!(disks.start(&journal, &job, on_fast(None)).is_ok());
}
