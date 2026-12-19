//! The machine is the paired node, not a person who happens to have the power.
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_gpu_jobs::fleet::snapshot::*;
use pack_gpu_jobs::fleet::{self, INVENTORY, OBSERVE, REPORT};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{body, declaration, fit, keys, scope_bounds, words};
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, Vault, decode, done, refused};

fn id(name: &str) -> Id {
    Id::of(Purpose::new("gpu.test_fleet"), &[name.as_bytes()])
}

fn lane(name: &str) -> Place {
    Place::whole_world(id(name))
}

fn capacity(size: u64) -> Capacity {
    Capacity {
        total: size,
        free: size,
        leased: 0,
        ceiling: size,
    }
}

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

fn paired() -> (Vault, Vault, Sample) {
    let (caller, relay) = calling_pack::calling(INVENTORY);
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(caller.clone(), relay);
    let mut home = Vault::open(build);
    home.install(&declaration());
    home.install(&caller);
    home.never_ask_for_reversible_work();
    let mut node = home.pair_a_second_machine();
    let machine = node.this_machine();
    home.give(machine, None, &[REPORT], Reach::Vault);
    home.exchange_with(&mut node);
    let sample = sample_at(machine.id, Moment(node.now()));
    (home, node, sample)
}

fn sample_at(machine: Id, at: Moment) -> Sample {
    Sample {
        stamp: Stamp {
            machine,
            membership: 2,
            boot: 4,
            seq: 7,
            at,
        },
        load: Load {
            threads: Some(capacity(4)),
            ram: Some(capacity(1024)),
            unheld_mib: Some(900),
            load_milli: Some(1234),
            pressure: Some(5),
            cards: vec![Card {
                slot: id("slot"),
                kind: Name::new("gpu"),
                vram: capacity(512),
                used_mib: 10,
                use_pct: 20,
            }],
            running: vec![(id("private"), Some(Moment(at.0 + 1000)))],
            strengths: vec![Name::new("training")],
        },
        probes: vec![],
    }
}

fn send(node: &mut Vault, sample: &Sample) {
    done(node.as_this_machine(REPORT, sample, lane("a")), &REPORT);
}

fn inventory(home: &mut Vault, machine: Id) -> Option<Snapshot> {
    home.owner(INVENTORY, &(machine, 0u32, 10u32), lane("a"))
}

fn persisted(home: &mut Vault, machine: Id) -> Snapshot {
    let key = RowKey::by_id(fleet::HEAD, machine);
    let (_, row) = home
        .stored_rows()
        .into_iter()
        .find(|(k, _)| *k == key)
        .unwrap();
    row.read_in_form().unwrap()
}

fn publish(home: &mut Vault, node: &mut Vault, sample: &Sample) -> Snapshot {
    send(node, sample);
    home.exchange_with(node);
    assert!(inventory(home, sample.stamp.machine).is_none());
    home.tick_after(31_000);
    inventory(home, sample.stamp.machine).expect("the job published the machine's report")
}

#[test]
fn mapped_storage_and_load() {
    let (mut home, mut node, mut sample) = paired();
    let map = [
        (id("equal").to_hex(), Value::Int(75)),
        (id("low").to_hex(), Value::Int(30)),
    ];
    for (key, value) in [
        (fleet::DEFAULT_RESERVE_MIB, Value::Int(90)),
        (fleet::RESERVE_MIB, Value::Map(map.into())),
        (fleet::PROBE_TIMEOUT_MS, Value::Int(10)),
    ] {
        let change = home.set(None, key, value);
        home.done_or_confirmed(change, &Name::new("setting.set"));
    }
    let a = lane("a");
    sample.probes = vec![
        probe("equal", a, 75),
        Probe {
            elapsed_ms: 10,
            ..probe("late", a, 100)
        },
        Probe {
            result: None,
            ..probe("missing", a, 0)
        },
        probe("low", a, 59),
    ];
    let head = publish(&mut home, &mut node, &sample);
    let disks = &head.places;
    assert_eq!(
        disks.iter().map(|d| d.reserve).collect::<Vec<_>>(),
        [75, 90, 90, 60]
    );
    assert!(matches!(
        &disks[0].state, State::Known(r, false) if r.free == 75 && r.folders.len() == 1
    ));
    assert!(matches!(disks[1].state, State::Timeout));
    assert!(matches!(disks[2].state, State::Unsupported));
    assert!(matches!(disks[3].state, State::Known(_, true)));
    assert_eq!(head.load.cards[0].slot, id("slot"));
    assert_eq!(head.load.running, sample.load.running);
    assert_eq!(head.load.load_milli, Some(1234));
    check_fit(&head);

    let machine = sample.stamp.machine;
    // Vault advances the clock ten milliseconds on each call.
    home.machine.at(sample.stamp.at.0 + 60_000 - 10);
    let exact = inventory(&mut home, machine).unwrap();
    assert_eq!(exact.age_ms, 60_000);
    assert!(!exact.stale);
    let old = inventory(&mut home, machine).unwrap();
    assert!(old.stale);
    assert_eq!(old.age_ms, 60_010);
    assert!(
        old.places
            .iter()
            .all(|d| d.at == sample.stamp.at && d.age_ms == old.age_ms)
    );
    let stored = persisted(&mut home, machine);
    assert_eq!(
        stored.age_ms,
        head.age_ms - 10,
        "inventory never rewrites the head"
    );
}

#[test]
fn scoped_inventory_read() {
    let (mut home, mut node, mut sample) = paired();
    let a = lane("a");
    let inside = Place {
        project: Axis::One(id("project")),
        ..a
    };
    sample.probes = vec![
        probe("foreign", lane("b"), 30),
        probe("first", a, 80),
        probe("foreign2", lane("b"), 40),
        probe("second", inside, 90),
    ];
    let full = publish(&mut home, &mut node, &sample);
    assert_eq!(full.places.len(), 4);
    assert!(!full.load.running.is_empty());
    let member = home.let_in("Bea", Some(a));
    home.give(
        Holder::person(member.person),
        None,
        &[INVENTORY],
        Reach::Vault,
    );
    let page = (sample.stamp.machine, 1u32, 1u32);
    let seen: Option<Snapshot> = home.done_by(Some(member.key), INVENTORY, &page, a);
    let seen = seen.unwrap();
    assert_eq!(seen.places.len(), 1);
    assert_eq!(seen.places[0].mount.id, id("second"));
    assert!(seen.load.running.is_empty());
    // The caller can see this machine even when the requested page is exhausted.
    let past = (sample.stamp.machine, 2u32, 1u32);
    let empty: Option<Snapshot> = home.done_by(Some(member.key), INVENTORY, &past, a);
    let empty = empty.unwrap();
    assert!(empty.places.is_empty());
    assert!(empty.load.running.is_empty());
    let none: Option<Snapshot> = home.done_by(Some(member.key), INVENTORY, &page, lane("c"));
    assert!(none.is_none());
    let relayed: Called = home.owner(calling_pack::CALL, &page, a);
    let nested: Option<Snapshot> = decode(&relayed.done.unwrap());
    let nested = nested.unwrap();
    assert!(
        nested.load.running.is_empty(),
        "the Owner did not call directly"
    );
    assert_eq!(nested.places[0].mount.id, id("second"));
}

#[test]
fn reports_follow_the_machine_across_boots() {
    let (mut home, mut node, mut sample) = paired();
    let a = lane("a");
    let wrong = refused(home.owner_answer(OBSERVE, &(), a));
    assert_eq!(wrong.word, fleet::WRONG_MACHINE);
    let other = sample_at(id("other"), sample.stamp.at);
    let wrong = refused(node.as_this_machine(REPORT, &other, a));
    assert_eq!(wrong.word, fleet::WRONG_MACHINE);
    send(&mut node, &sample);
    let first = sample.stamp.clone();
    for stamp in [
        first.clone(),
        Stamp {
            boot: 3,
            seq: 99,
            ..first
        },
        Stamp {
            membership: 1,
            seq: 8,
            ..first
        },
        Stamp {
            at: Moment(first.at.0 - 1),
            seq: 8,
            ..first
        },
        Stamp {
            at: Moment(node.now() + 1_000),
            seq: 8,
            ..first
        },
    ] {
        sample.stamp = stamp;
        let old = refused(node.as_this_machine(REPORT, &sample, lane("elsewhere")));
        assert_eq!(old.word, fleet::OLD_SAMPLE);
    }
    sample.stamp = Stamp {
        boot: 5,
        seq: 0,
        ..first
    };
    send(&mut node, &sample);
    home.exchange_with(&mut node);
    home.tick_after(31_000);
    let published_age = home.now() - first.at.0;
    let head = inventory(&mut home, first.machine).unwrap();
    assert_eq!((head.stamp.boot, head.stamp.seq), (5, 0));
    home.tick_after(31_000);
    let stored = persisted(&mut home, first.machine);
    assert_eq!(
        stored.age_ms, published_age,
        "the same sample is not published twice"
    );
    let rows = home.stored_rows();
    for kind in [fleet::PENDING, fleet::HEAD] {
        let keys: Vec<_> = rows
            .iter()
            .filter(|(key, _)| key.table == kind)
            .map(|(key, _)| key.clone())
            .collect();
        assert_eq!(keys, [RowKey::by_id(kind, first.machine)]);
    }
}

fn fit_inputs(machine: Id) -> (WorkloadPin, OrderRow, OfferRow) {
    let pin = WorkloadPin {
        spec: vec![],
        scope_form: Name::new("test.scope"),
        args: vec![],
        request: Request {
            memory_mib: 1024,
            threads: 4,
            disk_mib: 10,
            ..Request::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec![],
        retry_safe: true,
        resumable: false,
    };
    let order = OrderRow {
        workload: id("work"),
        request: pin.request.clone(),
        cutoff_ms: Some(50),
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
        network: NETWORK_NONE,
        placed_at: Moment(0),
    };
    let mut bounds = scope_bounds::required_of(&pin);
    bounds.extend_from_slice(scope_bounds::MINIMUM_CONTRACT);
    let offer = OfferRow {
        facts: ScopeFacts {
            machine,
            scopes: vec![pin.scope_form.clone()],
            bounds,
            tools: vec![],
            warm: vec![],
            devices: vec![],
            threads_total: 8,
            threads_free: 8,
            memory_total_mib: 2048,
            memory_free_mib: 2048,
            disk_free_mib: 10,
            running: vec![],
            ended: vec![],
            ready: true,
            drained_since: None,
        },
        execution: Name::new("on"),
        network: vec![],
        roles: vec![],
        accepts: Name::new("any"),
        keep_free: KeepFree::default(),
        drain_cleared_at: None,
        rented: None,
        seen_at: Moment(0),
    };
    (pin, order, offer)
}

proptest::proptest! {
    #[test]
    fn measured_capacity_can_only_restrict_a_scalar_fit(
        total in 0..2049u64, free in 0..2049u64, ceiling in 0..2049u64,
        disk in 8..13u64, measured in proptest::bool::ANY,
    ) {
        let machine = id("machine");
        let (pin, order, mut offer) = fit_inputs(machine);
        offer.facts.disk_free_mib = disk;
        let Sample { stamp, mut load, .. } = sample_at(machine, Moment(0));
        load.ram = measured.then_some(Capacity { total, free, ceiling, leased: 0 });
        let head = Snapshot { stamp, load, age_ms: 0, stale: false, places: vec![] };
        let scalar = fit::fit(&order, &pin, machine, &offer, Moment(0));
        let result = fleet::assess(Some(&head), &pin, &order, machine, &offer, Moment(0), 50);
        let enough = [total, free, ceiling].iter().all(|n| *n >= order.request.memory_mib);
        proptest::prop_assert_eq!(result.is_empty(), scalar.is_empty() && measured && enough);
        if scalar.is_empty() && (!measured || !enough) {
            proptest::prop_assert_eq!(&result[0].word, &words::MACHINE_NOT_READY);
            proptest::prop_assert_eq!(result[0].machine, Some(machine));
        }
    }
}

fn check_fit(head: &Snapshot) {
    let machine = head.stamp.machine;
    let (pin, order, mut offer) = fit_inputs(machine);
    let assess = |s: Option<&Snapshot>, offer: &OfferRow| {
        fleet::assess(s, &pin, &order, machine, offer, Moment(50), 50)
    };
    assert!(
        assess(Some(head), &offer).is_empty(),
        "mount states don't bind scalar disk"
    );
    let mut changed = head.clone();
    changed.load.ram.as_mut().unwrap().ceiling = 1023;
    assert!(!assess(Some(&changed), &offer).is_empty());
    changed.load.ram = None;
    assert!(!assess(Some(&changed), &offer).is_empty());
    // A missing reading cannot turn an impossible order into one that waits for RAM.
    let mut too_small = offer.clone();
    too_small.facts.memory_total_mib = 512;
    let reasons = assess(Some(&changed), &too_small);
    assert_eq!(reasons, assess(None, &too_small));
    assert!(pack_gpu_jobs::blocker::never_by_waiting(&[reasons]));
    changed.load.ram = head.load.ram.clone();
    changed.load.threads.as_mut().unwrap().free = 3;
    assert!(!assess(Some(&changed), &offer).is_empty());
    changed.load.threads = head.load.threads.clone();
    changed.stale = true;
    assert!(!assess(Some(&changed), &offer).is_empty());
    changed.stale = false;
    changed.stamp.machine = id("other");
    assert!(!assess(Some(&changed), &offer).is_empty());
    offer.facts.threads_total = 0;
    assert!(
        assess(None, &offer).is_empty(),
        "the original unmeasured offer"
    );
    assert!(!assess(Some(head), &offer).is_empty());
    offer.facts.threads_total = 8;
    offer.facts.disk_free_mib = 9;
    let scalar = fit::fit(&order, &pin, machine, &offer, Moment(50));
    assert_eq!(scalar[0].word, words::DISK_SHORT);
    assert_eq!(assess(Some(head), &offer), scalar);
    let expired = fleet::assess(Some(head), &pin, &order, machine, &offer, Moment(51), 50);
    assert_eq!(expired[0].word, words::MACHINE_NOT_READY);
    assert_eq!(expired[0].key, Some(keys::OFFER_STALE_AFTER_MS));
}
