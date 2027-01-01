//! The law of the plan: bytes are promised once, on the volume that takes them, and never below its reserve.

use crate::laboratory::{id, reading, scratch, snapshot};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use pack_gpu_jobs::fleet::{
    admission::Generation,
    disk::*,
    snapshot::{Disk, Mount, Reading, Snapshot, State},
};
use pack_gpu_jobs::words;
use proptest::prelude::*;

const MIB: u64 = 1 << 20;

fn disk(name: &str, role: Name, volume: &str, free: u64) -> Disk {
    Disk {
        mount: Mount {
            id: id(name),
            role,
            volume: id(volume),
            lane: Place::whole_world(id("a")),
            ..scratch("a")
        },
        reserve: 100,
        at: Moment(1),
        age_ms: 0,
        state: State::Known(reading(1_000, free), false),
    }
}

fn map(places: Vec<Disk>) -> Snapshot {
    let mut map = snapshot(None, None);
    map.stamp.machine = id("machine");
    map.stamp.at = Moment(1);
    map.stamp.boot = 2;
    map.stamp.seq = 3;
    map.load.threads = None;
    map.places = places;
    map
}

fn ask(bytes: u64, places: &[Spot]) -> Ask {
    Ask {
        machine: id("machine"),
        bytes,
        places: places.to_vec(),
        booking: false,
    }
}

fn hold(key: &str, on: On, mib: u64) -> Hold {
    Hold {
        key: id(key),
        on,
        bytes: mib * MIB,
    }
}

fn at(map: &Snapshot, holds: &[Hold], name: &str, bytes: u64) -> Candidate {
    let place = Place::whole_world(id("a"));
    let ask = ask(bytes, &[Spot::Place(id(name))]);
    let mut plan = plan(Some(map), holds, &ask, Some(&place));
    assert_eq!(plan.candidates.len(), 1);
    plan.candidates.remove(0)
}

#[test]
fn full_and_unknown_are_two_answers() {
    let check = |change: fn(&mut Disk), bytes| {
        let mut disk = disk("scratch", SCRATCH, "v", 400);
        change(&mut disk);
        at(&map(vec![disk]), &[], "scratch", bytes)
    };
    let unknown = |sample: Candidate, why| {
        assert_eq!(
            (sample.verdict, sample.room),
            (Verdict::NoAnswer(why), None)
        );
        assert_eq!(sample.verdict.word(), Some(words::DISK_UNKNOWN));
    };
    unknown(check(|d| d.state = State::Timeout, MIB), Why::NotMeasured);
    unknown(
        check(|d| d.state = State::Unsupported, MIB),
        Why::NotMeasured,
    );
    unknown(check(|d| d.mount.quota = Some(u64::MAX), MIB), Why::Unsound);
    unknown(check(|d| d.reserve = u64::MAX, MIB), Why::Unsound);
    for (total, free) in [(0, 0), (400, 401)] {
        let mut invalid = disk("scratch", SCRATCH, "v", 400);
        invalid.state = State::Known(
            Reading {
                total,
                free,
                used: 0,
                folders: vec![],
            },
            false,
        );
        unknown(at(&map(vec![invalid]), &[], "scratch", 0), Why::Unsound);
    }

    let full = check(|d| d.reserve = 400, MIB);
    assert_eq!((full.verdict, full.room), (Verdict::NoRoom, Some(0)));
    assert_eq!(full.verdict.word(), Some(words::DISK_SHORT));
    for (extra, verdict) in [(0, Verdict::Fits), (1, Verdict::NoRoom)] {
        let seen = check(|_| {}, 300 * MIB + extra);
        assert_eq!((seen.verdict, seen.room), (verdict, Some(300 * MIB)));
    }

    let ask = ask(0, &[]);
    let mut old = map(vec![disk("scratch", SCRATCH, "v", 400)]);
    let mut other = old.clone();
    (old.stale, other.stamp.machine) = (true, id("other"));
    for (map, why) in [
        (None, Why::NoSample),
        (Some(&old), Why::Stale),
        (Some(&other), Why::NoSample),
    ] {
        let plan = plan(map, &[], &ask, None);
        assert_eq!(plan.verdict(), Verdict::NoAnswer(why));
        assert_eq!((plan.first(), plan.generation), (None, None));
        assert_eq!(plan.candidates.len(), 3, "one for each entry of the list");
    }
    let measured = map(vec![disk("scratch", SCRATCH, "v", 400)]);
    let on = On::Volume(id("v"));
    let endless = ["one", "two"].map(|key| Hold {
        key: id(key),
        on,
        bytes: u64::MAX,
    });
    assert_eq!(
        at(&measured, &endless, "scratch", 0).verdict,
        Verdict::NoRoom
    );
}

#[test]
fn a_booking_needs_the_scratch_as_well() {
    let place = Place::whole_world(id("a"));
    let judged = |scratch: Option<Disk>, places: &[Spot], holds: &[Hold]| {
        let fast = disk("fast", FAST, "f", 900);
        let map = map([fast].into_iter().chain(scratch).collect());
        let booking = Ask {
            booking: true,
            ..ask(10 * MIB, places)
        };
        plan(Some(&map), holds, &booking, Some(&place))
    };
    let fast = [Spot::Role(FAST)];
    let whole = || Some(disk("scratch", SCRATCH, "s", 100));
    let good = judged(whole(), &fast, &[]);
    assert_eq!((good.verdict(), good.first), (Verdict::Fits, Some(0)));
    // The default of a job is the scratch, however much room there is elsewhere.
    let by_default = judged(whole(), &[], &[]);
    assert_eq!(by_default.candidates.len(), 1);
    assert_eq!(by_default.candidates[0].place, Some(id("scratch")));
    assert_eq!(by_default.verdict(), Verdict::NoRoom);

    let veto = |plan: Plan, verdict: Verdict| {
        assert_eq!(plan.candidates[0].verdict, Verdict::Fits);
        assert_eq!((plan.first, plan.scratch), (None, Some(verdict)));
        assert_eq!(plan.verdict(), verdict);
    };
    let low = Some(disk("scratch", SCRATCH, "s", 99));
    veto(judged(low, &fast, &[]), Verdict::NoRoom);
    // A promise on the scratch takes from the same reserve before a byte of it is written.
    let promised = [hold("scalar", On::Scratch, 1)];
    veto(judged(whole(), &fast, &promised), Verdict::NoRoom);
    let mut silent = whole();
    silent.as_mut().unwrap().state = State::Timeout;
    veto(
        judged(silent, &fast, &[]),
        Verdict::NoAnswer(Why::NotMeasured),
    );
    veto(judged(None, &fast, &[]), Verdict::NoAnswer(Why::NotMapped));
}

#[test]
fn a_lease_follows_its_volume_into_a_newer_map() {
    let machine = map(vec![
        disk("fast", FAST, "v", 400),
        disk("scratch", SCRATCH, "s", 500),
    ]);
    let booking = Ask {
        booking: true,
        ..ask(300 * MIB, &[Spot::Role(FAST)])
    };
    let lease = plan(Some(&machine), &[], &booking, None).lease(id("key"), &machine);
    let lease = lease.expect("the fast disk takes exactly this much");
    assert_eq!((lease.place, lease.volume), (id("fast"), id("v")));
    assert_eq!((lease.bytes, lease.scratch), (300 * MIB, false));

    // Its own hold is not in its way, whether or not the machine shows it already; a rival's is.
    let own = [lease.hold()];
    assert_eq!(lease.renewed(Some(&machine), &own, None), Ok(lease.clone()));
    let mut shown = machine.clone();
    shown.load.running = vec![(lease.key, None)];
    assert_eq!(lease.renewed(Some(&shown), &own, None), Ok(lease.clone()));
    let rival = [lease.hold(), hold("rival", On::Volume(id("v")), 1)];
    let refused = lease.renewed(Some(&machine), &rival, None);
    assert_eq!(refused, Err(Verdict::NoRoom));

    let mut later = machine.clone();
    later.stamp.boot += 1;
    let renewed = lease.renewed(Some(&later), &own, None).unwrap();
    assert_eq!(renewed.generation, Generation::of(&later.stamp));
    assert_eq!(renewed.addressed(&machine), Err(Why::Stale), "back in time");
    later.places[0].mount.volume = id("another");
    assert_eq!(lease.addressed(&later), Err(Why::Moved));
    let refused = lease.renewed(Some(&later), &own, None);
    assert_eq!(refused, Err(Verdict::NoAnswer(Why::Moved)));
    later.places.remove(0);
    assert_eq!(lease.addressed(&later), Err(Why::NotMapped));
}

const FREE: u64 = 100;
const RESERVE: u64 = 60;
/// What the fast place may hold of the volume it shares with the scratch.
const QUOTA: u64 = 30;

#[derive(Clone, Debug)]
enum Step {
    Claim(bool, u64),
    Write(usize, u64),
    End(usize),
    Sample,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (any::<bool>(), 0..45_u64).prop_map(|(fast, mib)| Step::Claim(fast, mib)),
        3 => (0..6_usize, 0..30_u64).prop_map(|(at, mib)| Step::Write(at, mib)),
        1 => (0..6_usize).prop_map(Step::End),
        2 => Just(Step::Sample),
    ]
}

/// The leases that stand and, once its payload has started, what each has written.
#[derive(Default)]
struct Machine(Vec<(Lease, Option<u64>)>);

impl Machine {
    fn holds(&self) -> Vec<Hold> {
        self.0.iter().map(|(lease, _)| lease.hold()).collect()
    }

    fn promised(&self, name: Option<&str>) -> u64 {
        let on = |lease: &Lease| name.is_none_or(|name| lease.place == id(name));
        let leases = self.0.iter().map(|(lease, _)| lease);
        leases
            .filter(|lease| on(lease))
            .map(|lease| lease.bytes / MIB)
            .sum()
    }

    fn sample(&self) -> Snapshot {
        let started = || {
            self.0
                .iter()
                .filter_map(|(l, written)| Some((l, (*written)?)))
        };
        let written: u64 = started().map(|(_, mib)| mib).sum();
        let place = |name: &str, role: Name, quota: Option<u64>| {
            let mut disk = disk(name, role, "v", FREE - written);
            let of_it = || started().filter(|(lease, _)| lease.place == id(name));
            disk.reserve = RESERVE;
            disk.mount.quota = quota;
            disk.mount.booked = of_it().map(|(lease, _)| lease.bytes / MIB).sum();
            if let State::Known(reading, _) = &mut disk.state {
                let folders = of_it().filter(|(_, mib)| *mib > 0);
                reading.folders = folders.map(|(lease, mib)| (lease.key, mib)).collect();
            }
            disk
        };
        let mut map = map(vec![
            place("fast", FAST, Some(QUOTA)),
            place("scratch", SCRATCH, None),
        ]);
        map.load.running = started().map(|(lease, _)| (lease.key, None)).collect();
        map
    }
}

fn figure() -> impl Strategy<Value = u64> {
    prop_oneof![4 => 0..9_u64, 1 => any::<u64>()]
}

fn amount() -> impl Strategy<Value = u64> {
    prop_oneof![4 => 0..9 * MIB, 1 => any::<u64>()]
}

proptest! {
    /// Whatever claims, writes and ends lie between two samples, two places of one volume are never promised more
    /// than it has above its reserve. And once the machine shows every claim, what is left is exactly what nobody
    /// was promised: a promise that reaches the disk leaves the ledger's side of the sum.
    #[test]
    fn bytes_are_promised_once(steps in prop::collection::vec(step(), 1..60)) {
        let mut machine = Machine::default();
        let mut map = machine.sample();
        for (n, step) in steps.into_iter().enumerate() {
            match step {
                Step::Claim(fast, mib) => {
                    let role = if fast { FAST } else { SCRATCH };
                    let mut ask = ask(mib * MIB, &[Spot::Role(role)]);
                    ask.booking = true;
                    let plan = plan(Some(&map), &machine.holds(), &ask, None);
                    let lease = plan.lease(id(&n.to_string()), &map);
                    machine.0.extend(lease.map(|lease| (lease, None)));
                }
                Step::Write(at, mib) => {
                    if let Some((lease, written)) = machine.0.get_mut(at) {
                        *written = Some((written.unwrap_or(0) + mib).min(lease.bytes / MIB));
                    }
                }
                Step::End(at) if at < machine.0.len() => drop(machine.0.remove(at)),
                Step::End(_) => {}
                Step::Sample => map = machine.sample(),
            }
            prop_assert!(machine.promised(None) + RESERVE <= FREE);
            prop_assert!(machine.promised(Some("fast")) <= QUOTA);
        }
        for (_, written) in &mut machine.0 {
            written.get_or_insert(0);
        }
        let (map, holds) = (machine.sample(), machine.holds());
        let left = FREE - RESERVE - machine.promised(None);
        let in_quota = QUOTA - machine.promised(Some("fast"));
        prop_assert_eq!(at(&map, &holds, "scratch", 0).room, Some(left * MIB));
        prop_assert_eq!(at(&map, &holds, "fast", 0).room, Some(left.min(in_quota) * MIB));
    }

    /// Of any figures at all, however large, only bytes that are there are ever said to fit.
    #[test]
    fn a_fit_is_never_a_wrapped_number(
        figures in prop::collection::vec((figure(), figure(), figure(), figure(), figure()), 1..4),
        held in prop::collection::vec(amount(), 0..4),
        bytes in amount(),
    ) {
        let places = figures.iter().enumerate().map(|(n, (free, reserve, quota, booked, total))| {
            let mut disk = disk(&n.to_string(), SCRATCH, "v", 0);
            (disk.reserve, disk.mount.booked) = (*reserve, *booked);
            disk.mount.quota = Some(*quota);
            let reading = Reading { total: *total, free: *free, used: 0, folders: Vec::new() };
            disk.state = State::Known(reading, false);
            disk
        });
        let map = map(places.collect());
        let holds: Vec<Hold> = held.iter().map(|bytes| Hold {
            key: id("held"),
            on: On::Volume(id("v")),
            bytes: *bytes,
        }).collect();
        let sum = |mib: u64| i128::from(mib) * i128::from(MIB);
        let taken = i128::from(bytes) + held.iter().map(|bytes| i128::from(*bytes)).sum::<i128>();
        let judged = plan(Some(&map), &holds, &ask(bytes, &[]), None);
        prop_assert_eq!(judged.candidates.len(), figures.len() + 2);
        let least_free = figures.iter().map(|f| f.0).min().unwrap();
        let reserve = figures.iter().map(|f| f.1).max().unwrap();
        let on_disk = taken <= sum(least_free) - sum(reserve);
        for (candidate, (_, _, quota, booked, _)) in judged.candidates[1..].iter().zip(&figures) {
            let fits = candidate.verdict == Verdict::Fits;
            let there = on_disk && taken <= sum(*quota) - sum(*booked);
            prop_assert!(there || !fits, "{candidate:?}");
            let known = !matches!(candidate.verdict, Verdict::NoAnswer(_));
            prop_assert!(fits == there || !known, "{candidate:?}");
        }
    }
}
