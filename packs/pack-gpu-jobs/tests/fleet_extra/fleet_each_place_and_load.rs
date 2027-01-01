//! What a machine tells of its disks and its load, published at home, and shown to each reader in their own place.

use crate::laboratory::*;
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use pack_gpu_jobs::fleet::snapshot::*;
use pack_gpu_jobs::fleet::{self, INVENTORY, REPORT};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{blocker, fit, keys, words};
use proofs_host::{calling_pack, decode, done};

fn probe(name: &str, lane: Place, free: u64) -> Probe {
    Probe {
        mount: Mount {
            id: id(name),
            role: Name::new("data"),
            volume: id("volume"),
            lane,
            floor: 60,
            booked: 7,
            quota: Some(180),
        },
        elapsed_ms: 9,
        result: Some(Reading {
            total: 200,
            free,
            used: 200 - free,
            folders: vec![(id("folder"), 8)],
        }),
    }
}

/// The node reports these disks; home publishes them, and nothing before.
fn published(rig: &mut Rig, probes: Vec<Probe>) -> Snapshot {
    let told = Sample {
        probes,
        ..rig.sample(&[id("private")])
    };
    done(rig.node.as_this_machine(REPORT, &told, world()), &REPORT);
    rig.sync();
    let ask = (rig.node_id, 0u32, 10u32);
    let early: Option<Snapshot> = rig.home.owner(INVENTORY, &ask, world());
    assert!(early.is_none());
    rig.publish();
    let head: Option<Snapshot> = rig.home.owner(INVENTORY, &ask, world());
    head.unwrap()
}

/// Each disk keeps the most of its own reserve, the machine's floor and the default; late and missing answers are
/// told apart, and the whole head goes stale one moment after its age.
#[test]
fn mapped_storage_and_load() {
    let mut rig = Rig::open();
    let own = [("equal", 75), ("low", 30)];
    let own = own.map(|(name, mib)| (id(name).to_hex(), Value::Int(mib)));
    rig.home
        .put_setting(fleet::DEFAULT_RESERVE_MIB, Value::Int(90));
    rig.home
        .put_setting(fleet::RESERVE_MIB, Value::Map(own.into()));
    rig.home
        .put_setting(fleet::PROBE_TIMEOUT_MS, Value::Int(10));
    let (mut late, mut missing) = (probe("late", world(), 100), probe("missing", world(), 0));
    late.elapsed_ms = 10;
    missing.result = None;
    let probes = vec![
        probe("equal", world(), 75),
        late,
        missing,
        probe("low", world(), 59),
    ];
    let head = published(&mut rig, probes);
    let reserves: Vec<u64> = head.places.iter().map(|disk| disk.reserve).collect();
    assert_eq!(reserves, [75, 90, 90, 60]);
    let states: Vec<&State> = head.places.iter().map(|disk| &disk.state).collect();
    assert!(
        matches!(
            states[..],
            [
                State::Known(_, false),
                State::Timeout,
                State::Unsupported,
                State::Known(_, true)
            ]
        ),
        "{states:?}"
    );
    let at = head.stamp.at;
    let mut told = |age: u64| -> Snapshot {
        // The call moves the clock ten milliseconds on.
        rig.home.machine.at(at.0 + age - 10);
        let head: Option<Snapshot> =
            rig.home
                .owner(INVENTORY, &(rig.node_id, 0u32, 10u32), world());
        head.unwrap()
    };
    let (exact, old) = (told(60_000), told(60_001));
    assert_eq!(
        (exact.age_ms, exact.stale, old.stale),
        (60_000, false, true)
    );
    assert!(
        old.places
            .iter()
            .all(|disk| disk.at == at && disk.age_ms == old.age_ms)
    );
}

/// Where nobody set a reserve, and the machine asks for none, a disk keeps nothing back: the last of it is still room.
#[test]
fn a_disk_nobody_set_a_reserve_for_keeps_nothing_back() {
    let mut rig = Rig::open();
    let mut last = probe("almost full", world(), 1);
    last.mount.floor = 0;
    let head = published(&mut rig, vec![last]);
    let disk = &head.places[0];
    assert_eq!(disk.reserve, 0);
    assert!(
        matches!(disk.state, State::Known(_, false)),
        "{:?}",
        disk.state
    );
}

/// A reader is shown the disks of their own place, paged as if there were no others, and never what runs.
#[test]
fn scoped_inventory_read() {
    let mut rig = Rig::of(vault_with_a_caller_of(INVENTORY));
    let (a, b) = (facet("a"), facet("b"));
    let probes = [
        ("foreign", b, 30),
        ("first", a, 80),
        ("foreign2", b, 40),
        ("second", a, 90),
    ];
    let head = published(
        &mut rig,
        probes.map(|(name, at, free)| probe(name, at, free)).into(),
    );
    assert_eq!((head.places.len(), head.load.running.len()), (4, 1));
    let bea = rig.home.let_in("Bea", Some(a));
    rig.home
        .give(Holder::person(bea.person), None, &[INVENTORY], Reach::Vault);
    for (from, at, shown) in [
        (1u32, a, Some(vec![id("second")])),
        (2, a, Some(vec![])),
        (1, facet("c"), None),
    ] {
        let ask = (rig.node_id, from, 1u32);
        let seen: Option<Snapshot> = rig.home.done_by(Some(bea.key), INVENTORY, &ask, at);
        assert!(
            seen.as_ref()
                .is_none_or(|seen| seen.load.running.is_empty())
        );
        let disks = |seen: Snapshot| {
            seen.places
                .iter()
                .map(|disk| disk.mount.id)
                .collect::<Vec<Id>>()
        };
        assert_eq!(seen.map(disks), shown);
    }
    // Through another pack the Owner is shown no more than anyone.
    let ask = (rig.node_id, 0u32, 9u32);
    let through: calling_pack::Called = rig.home.owner(calling_pack::CALL, &ask, world());
    let through: Option<Snapshot> = decode(&through.done.unwrap());
    assert!(through.unwrap().load.running.is_empty());
}

/// A measured machine takes an order only where its fresh reading has the room; what its offer lacks is said first,
/// and a reading that is missing turns no impossible order into one that waits.
#[test]
fn a_reading_joins_the_offer() {
    let machine = id("card");
    let mut head = snapshot(Some(10), capacity(1_024, 1_024));
    head.load.threads = capacity(4, 4);
    let mut pin = pin("fits");
    (
        pin.request.memory_mib,
        pin.request.threads,
        pin.request.disk_mib,
    ) = (1_024, 4, 10);
    let asked = order_of(id("work"));
    let order = OrderRow {
        workload: asked.workload,
        request: pin.request.clone(),
        cutoff_ms: Some(50),
        limits: asked.limits,
        wishes: asked.wishes,
        class: asked.class,
        wait: asked.wait,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
        network: NETWORK_NONE,
        placed_at: Moment(0),
    };
    let offer = |change: &dyn Fn(&mut ScopeFacts)| {
        let mut facts = facts(machine);
        change(&mut facts);
        offered(facts, Moment(1_000))
    };
    let assess = |head: Option<&Snapshot>, offer: &OfferRow, now| {
        fleet::assess(head, &pin, &order, machine, offer, Moment(now), 50)
    };
    let whole = offer(&|_| {});
    assert!(assess(Some(&head), &whole, 1_050).is_empty());
    let changes: [&dyn Fn(&mut Snapshot); 5] = [
        &|head| head.load.ram = capacity(1_023, 1_023),
        &|head| head.load.ram = None,
        &|head| head.load.threads = capacity(4, 3),
        &|head| head.stale = true,
        &|head| head.stamp.machine = id("another"),
    ];
    for change in changes {
        let mut head = head.clone();
        change(&mut head);
        assert!(!assess(Some(&head), &whole, 1_050).is_empty());
    }
    let small = offer(&|facts| facts.memory_total_mib = 512);
    let unread = Snapshot {
        load: Load {
            ram: None,
            ..head.load.clone()
        },
        ..head.clone()
    };
    let reasons = assess(Some(&unread), &small, 1_050);
    assert_eq!(reasons, assess(None, &small, 1_050));
    assert!(blocker::never_by_waiting(&[reasons]));
    let short = offer(&|facts| facts.disk_free_mib = 9);
    let first = fit::fit(&order, &pin, machine, &short, Moment(1_050));
    assert_eq!(
        (&first[0].word, assess(Some(&head), &short, 1_050)),
        (&words::DISK_SHORT, first.clone())
    );
    let stale = [Blocker {
        word: words::MACHINE_NOT_READY,
        machine: Some(machine),
        key: Some(keys::OFFER_STALE_AFTER_MS),
        clears_at: None,
    }];
    assert_eq!(assess(Some(&head), &whole, 1_051), stale);

    // A machine can miss one publication. Neither a slow cadence nor an old clock can shorten its window.
    proptest::proptest!(|(configured: u64, cadence: u64, now: u64)| {
        let window = fit::window_of(configured, cadence);
        let deadline = u128::from(whole.seen_at.0) + u128::from(configured).max(2 * u128::from(cadence));
        let last = u64::try_from(deadline).unwrap_or(u64::MAX);
        for at in [0, now, last, last.saturating_add(1)] {
            let got = fleet::assess(Some(&head), &pin, &order, machine, &whole, Moment(at), window);
            let expected: &[Blocker] = if u128::from(at) > deadline { &stale } else { &[] };
            proptest::prop_assert_eq!(got.as_slice(), expected);
        }
    });
}
