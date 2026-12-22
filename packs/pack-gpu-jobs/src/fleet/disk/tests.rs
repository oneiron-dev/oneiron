//! The law of the plan: bytes are promised once, on the volume that takes them, and never below its reserve.

use super::*;
use crate::fleet::snapshot::{Load, Mount, Stamp};
use core_pack_api::base::fingerprint::Purpose;
use proptest::prelude::*;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("gpu.test_disk"), &[name.as_bytes()])
}

fn lane(name: &str) -> Place {
    Place::whole_world(id(name))
}

/// A measured place of the lane `a`: `free` of 1000 MiB, 100 of them reserved.
fn disk(name: &str, role: Name, volume: &str, free: u64) -> Disk {
    let reading = Reading {
        total: 1_000,
        free,
        used: 1_000 - free,
        folders: Vec::new(),
    };
    Disk {
        mount: Mount {
            id: id(name),
            role,
            volume: id(volume),
            lane: lane("a"),
            floor: 0,
            booked: 0,
            quota: None,
        },
        reserve: 100,
        at: Moment(1),
        age_ms: 0,
        state: State::Known(reading, false),
    }
}

fn map(places: Vec<Disk>) -> Snapshot {
    Snapshot {
        stamp: Stamp {
            machine: id("machine"),
            membership: 1,
            boot: 2,
            seq: 3,
            at: Moment(1),
        },
        age_ms: 0,
        stale: false,
        load: Load {
            threads: None,
            ram: None,
            unheld_mib: None,
            load_milli: None,
            pressure: None,
            cards: Vec::new(),
            running: Vec::new(),
            strengths: Vec::new(),
        },
        places,
    }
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

/// What the plan says of one place.
fn at(map: &Snapshot, holds: &[Hold], name: &str, bytes: u64) -> Candidate {
    let place = lane("a");
    let ask = ask(bytes, &[Spot::Place(id(name))]);
    let mut plan = plan(Some(map), holds, &ask, Some(&place));
    assert_eq!(plan.candidates.len(), 1);
    plan.candidates.remove(0)
}

/// The place takes exactly `mib`: they fit, and one byte more does not.
#[track_caller]
fn takes(map: &Snapshot, holds: &[Hold], name: &str, mib: u64) {
    let whole = at(map, holds, name, mib * MIB);
    assert_eq!(
        (whole.verdict, whole.room),
        (Verdict::Fits, Some(mib * MIB))
    );
    let more = at(map, holds, name, mib * MIB + 1);
    assert_eq!((more.verdict, more.room), (Verdict::NoRoom, whole.room));
}

#[test]
fn full_and_unknown_are_two_answers() {
    let of = |change: fn(&mut Disk)| {
        let mut disk = disk("scratch", SCRATCH, "v", 400);
        change(&mut disk);
        at(&map(vec![disk]), &[], "scratch", MIB)
    };
    let no_answer = |change: fn(&mut Disk), why: Why| {
        let seen = of(change);
        assert_eq!((seen.verdict, seen.room), (Verdict::NoAnswer(why), None));
        assert_eq!(seen.verdict.word(), Some(words::DISK_UNKNOWN));
    };
    no_answer(|disk| disk.state = State::Timeout, Why::NotMeasured);
    no_answer(|disk| disk.state = State::Unsupported, Why::NotMeasured);
    no_answer(|disk| disk.mount.quota = Some(u64::MAX), Why::Unsound);
    no_answer(|disk| disk.reserve = u64::MAX, Why::Unsound);
    let reading = |total, free| {
        let (used, folders) = (0, Vec::new());
        State::Known(
            Reading {
                total,
                free,
                used,
                folders,
            },
            false,
        )
    };
    let mut unsound = disk("scratch", SCRATCH, "v", 400);
    for (total, free) in [(0, 0), (400, 401)] {
        unsound.state = reading(total, free);
        let seen = at(&map(vec![unsound.clone()]), &[], "scratch", 0);
        assert_eq!(seen.verdict, Verdict::NoAnswer(Why::Unsound));
    }
    let full = of(|disk| disk.reserve = 400);
    assert_eq!((full.verdict, full.room), (Verdict::NoRoom, Some(0)));
    assert_eq!(full.verdict.word(), Some(words::DISK_SHORT));

    // A machine that offers its scalar alone, a sample that is too old and one of another machine.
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
    // More bytes than there are can be promised on no disk, and nothing wraps around.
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
    let place = lane("a");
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
    // The place came back as another disk, which has more room than the lease wants.
    later.places[0].mount.volume = id("another");
    assert_eq!(lease.addressed(&later), Err(Why::Moved));
    let refused = lease.renewed(Some(&later), &own, None);
    assert_eq!(refused, Err(Verdict::NoAnswer(Why::Moved)));
    later.places.remove(0);
    assert_eq!(lease.addressed(&later), Err(Why::NotMapped));
}

#[test]
fn a_launch_carries_the_leased_place_and_its_volume() {
    let listed = [
        Spot::Role(SCRATCH),
        Spot::Role(FAST),
        Spot::Place(id("cold")),
    ];
    let by_place = format!("{BOUND}.{}", id("cold").to_hex());
    let require = [
        "gpu.require.processes",
        "gpu.require.disk",
        "gpu.require.disk.fast",
        by_place.as_str(),
        "gpu.require.diskless",
    ];
    let require = require.map(|bound| Name::parse(bound).unwrap());
    assert_eq!(named(&require), listed);
    assert_eq!(selected(&require), None, "an ask is no selection");
    let machine = map(vec![disk("scratch", SCRATCH, "v", 400)]);
    let lease = plan(Some(&machine), &[], &ask(1, &[]), None).lease(id("key"), &machine);
    let bounds = lease.unwrap().bounds();
    assert_eq!(selected(&bounds), Some((id("scratch"), id("v"))));
    assert_eq!(named(&bounds), [Spot::Place(id("scratch"))]);
}

#[test]
fn a_launch_carries_the_place_of_its_order() {
    let machine = map(vec![disk("scratch", SCRATCH, "v", 400)]);
    let lease = plan(Some(&machine), &[], &ask(1, &[]), None).lease(id("key"), &machine);
    let bounds = lease.unwrap().bounds();
    assert_eq!(lane_of(&bounds), None, "a launch that does not say it");
    // Each axis by itself, whole or named.
    for named_axes in 0..8 {
        let axis = |bit: u32, name: &str| match (named_axes >> bit) & 1 {
            0 => Axis::Whole,
            _ => Axis::One(id(name)),
        };
        let place = Place {
            facet: axis(0, "facet"),
            relationship: axis(1, "relationship"),
            project: axis(2, "project"),
            ..lane("a")
        };
        let require = [&bounds[..], &lane_bounds(&place)].concat();
        assert_eq!(lane_of(&require), Some(place));
        assert_eq!(selected(&require), selected(&bounds));
        assert_eq!(named(&require), named(&bounds), "no disk is asked for");
    }
}

/// The disk of the simulation, in MiB: what is free on it at first, and how much of that its reserve is.
const FREE: u64 = 100;
const RESERVE: u64 = 60;
/// What the fast place may hold of the volume it shares with the scratch.
const QUOTA: u64 = 30;

#[derive(Clone, Debug)]
enum Step {
    /// A claim of so many MiB on the fast place or the scratch, on the last sample.
    Claim(bool, u64),
    /// The payload of one claim starts, or goes on, and writes up to so many MiB.
    Write(usize, u64),
    /// It ends and its folder is removed.
    End(usize),
    /// The machine measures itself.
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

/// A figure of a sample, in MiB.
fn figure() -> impl Strategy<Value = u64> {
    prop_oneof![4 => 0..9_u64, 1 => any::<u64>()]
}

/// Bytes that are asked for, or promised.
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
        for (candidate, (_, _, quota, booked, _)) in judged.candidates[1..].iter().zip(&figures) {
            let fits = candidate.verdict == Verdict::Fits;
            let on_disk = figures.iter().all(|(free, reserve, ..)| {
                figures.iter().all(|other| taken <= sum(*free) - sum(other.1.max(*reserve)))
            });
            let there = on_disk && taken <= sum(*quota) - sum(*booked);
            prop_assert!(there || !fits, "{candidate:?}");
            let known = !matches!(candidate.verdict, Verdict::NoAnswer(_));
            prop_assert!(fits == there || !known, "{candidate:?}");
        }
    }
}
