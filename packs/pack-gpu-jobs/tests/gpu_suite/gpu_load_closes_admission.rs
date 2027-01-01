//! A machine whose measured load is over the Owner's marks, or is not known, is given no new work, and nothing that
//! runs there is touched.

use crate::laboratory::*;
use core_grant::{Reach, setting_key_power};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use pack_gpu_jobs::blocker::{Clearing, clearing};
use pack_gpu_jobs::declaration::retry_entry;
use pack_gpu_jobs::fleet::admission::{
    self, EffectiveMarks, Generation, Observations, READER_BOUND, VerifiedMark,
};
use pack_gpu_jobs::fleet::snapshot::{Sample, Snapshot};
use pack_gpu_jobs::fleet::{HEAD, PENDING, STALE_AFTER_MS};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{PACK, jobs, keys, verbs, words};
use proofs_host::{LetIn, decode, done};

const HIGH: Name = keys::MACHINE_PRESSURE_HIGH_PERMILLE;
const FLOOR: Name = keys::MACHINE_FREE_FLOOR_PERMILLE;
/// The marks the Owner sets here: with none set, no reading closes a machine.
const MARKS: [(Name, i64); 2] = [(HIGH, 900), (FLOOR, 100)];
const UNKNOWN: [Name; 2] = [words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN];
const PLACED: OrderState = OrderState::Placed { n: 1 };

fn mark(rig: &mut Rig) {
    for (key, permille) in MARKS {
        rig.home.put_setting(key, Value::Int(permille));
    }
}

fn marked() -> Rig {
    let mut rig = Rig::open();
    mark(&mut rig);
    rig
}

fn fleet() -> Rig {
    let mut rig = marked();
    rig.serve();
    rig
}

fn submit_to_node(rig: &mut Rig, tag: &str) -> Id {
    let order = rig.order(tag, rig.node_id, world());
    rig.place();
    order
}

fn delegate(rig: &mut Rig) -> LetIn {
    let bea = rig.home.let_in("Bea", None);
    let set = Name::new("setting.set");
    let powers = [
        set,
        setting_key_power(&HIGH).unwrap(),
        setting_key_power(&FLOOR).unwrap(),
    ];
    rig.home
        .give(Holder::person(bea.person), None, &powers, Reach::Vault);
    bea
}

fn sets(rig: &mut Rig, who: LetIn, key: Name, value: i64) {
    let set = rig.home.set_signed(Some(who.key), key, Value::Int(value));
    rig.home.done_or_confirmed(set, &Name::new("setting.set"));
}

#[test]
fn a_machine_nobody_set_a_mark_for_is_closed_by_no_reading() {
    let mut rig = Rig::open();
    rig.serve();
    let full = || capacity(1_000, 0);
    for (tag, pressure, ram) in [
        ("under full load", Some(1_000), full()),
        ("with no figure", None, None),
    ] {
        rig.measured(pressure, ram);
        let order = submit_to_node(&mut rig, tag);
        assert_eq!(rig.state(order), PLACED, "{tag}");
    }
    mark(&mut rig);
    rig.serve();
    rig.measured(Some(1_000), full());
    let order = submit_to_node(&mut rig, "under the marks");
    let both = [words::PRESSURE_HIGH, words::FREE_MEMORY_LOW];
    assert_eq!(rig.why(order), both);
    for (key, _) in MARKS {
        rig.home.clear_setting(key);
    }
    rig.place();
    assert_eq!(rig.state(order), PLACED);
}

/// The mark itself is still room; past it the machine is out before any choice, whoever wished for it, and a wait
/// ends at the first placing that sees room again.
#[test]
fn measured_veto_changes_the_winner() {
    let mut rig = fleet();
    let (home, node) = (rig.home_id, rig.node_id);
    rig.home
        .put_setting(keys::DECIDE_FILLED_BY, Value::Text(STAND_IN.to_string()));
    rig.scope.known().picks = Some(node);
    let wished = |rig: &mut Rig, tag: &str| {
        let order = order(&mut rig.home, &pin(tag), world(), |o| {
            o.wishes.machine = Some(node)
        });
        rig.scope.known().options.clear();
        rig.place();
        rig.seen(order).placements[0].1.machine
    };
    rig.measured(Some(900), capacity(1_000, 100));
    assert_eq!(wished(&mut rig, "at the marks"), node);
    rig.measured(Some(901), capacity(1_000, 500));
    assert_eq!(wished(&mut rig, "over one"), home);
    let offered = rig.scope.known().options.concat();
    assert!(!offered.contains(&node.to_hex()));

    rig.measured(Some(950), capacity(1_000, 99));
    let order = submit_to_node(&mut rig, "for the node alone");
    let both = vec![
        (words::PRESSURE_HIGH, Some(HIGH)),
        (words::FREE_MEMORY_LOW, Some(FLOOR)),
    ];
    assert_eq!(reasons(&rig.state(order), node), both);
    rig.measured(Some(200), capacity(1_000, 500));
    rig.place();
    assert_eq!(rig.state(order), PLACED);
    assert!(rig.serve_node().launched.contains(&(order, 1)));
    assert!(rig.scope.asked("stop", node).is_empty());
}

/// A machine never measured is placed by its leases, whatever marks others set. Once it has a reader or a first
/// reading it needs a fresh one: a late, missing or erased reading closes it, and dropping the reader opens nothing.
#[test]
fn after_first_reading_missing_or_stale_reading_closes_admission() {
    let mut rig = fleet();
    let node = rig.node_id;
    let bea = delegate(&mut rig);
    for (key, value) in [(STALE_AFTER_MS, 120_000), (HIGH, 1_000), (FLOOR, 0)] {
        sets(&mut rig, bea, key, value);
    }
    let first = submit_to_node(&mut rig, "never measured");
    assert_eq!(rig.state(first), PLACED);
    let reader = |facts: &mut ScopeFacts| facts.bounds.push(READER_BOUND);
    rig.scope.tell(node, reader);
    rig.serve_node();
    let order = submit_to_node(&mut rig, "with a reader");
    let stale = UNKNOWN.map(|word| (word, Some(STALE_AFTER_MS)));
    assert_eq!(
        reasons(&rig.state(order), node),
        stale,
        "a stretch by another than the Owner"
    );
    rig.home.clear_setting(STALE_AFTER_MS);
    mark(&mut rig);
    rig.scope.tell(node, |facts| drop(facts.bounds.pop()));
    rig.serve_node();
    rig.place();
    assert_eq!(rig.why(order), UNKNOWN);

    rig.measured(Some(950), capacity(1_000, 500));
    rig.place();
    assert_eq!(rig.why(order), [words::PRESSURE_HIGH]);
    rig.later(61_000);
    rig.place();
    assert_eq!(reasons(&rig.state(order), node), stale);
    rig.measured(None, capacity(0, 0));
    rig.place();
    let missing = [
        (words::PRESSURE_UNKNOWN, Some(HIGH)),
        (words::FREE_MEMORY_UNKNOWN, Some(FLOOR)),
    ];
    assert_eq!(reasons(&rig.state(order), node), missing);
    rig.measured(Some(100), capacity(1_000, 0));
    rig.place();
    assert_eq!(
        rig.why(order),
        [words::FREE_MEMORY_LOW],
        "zero is a reading"
    );

    rig.serve_node();
    let rows = rig.home.rows_and_reopen();
    for table in [PENDING, HEAD] {
        let key = RowKey::by_id(table, node);
        let at = rows.iter().find(|(own, _)| *own == key).unwrap().1.place;
        rig.home.erase(&key, at);
    }
    rig.sync();
    rig.place();
    assert_eq!(
        rig.why(order),
        UNKNOWN,
        "no reading left is not never measured"
    );
}

/// The Owner's widest mark, and nobody else's, opens a machine whose platform gives no figure, at the next placing;
/// each mark opens its own reading alone, and a narrower one closes the machine again once that machine serves.
#[test]
fn owners_widest_mark_opens_missing_reading_and_nothing_else_does() {
    let mut rig = fleet();
    rig.measured(None, None);
    let order = submit_to_node(&mut rig, "no figure");
    let bea = delegate(&mut rig);
    for (key, widest) in [(HIGH, 1_000), (FLOOR, 0)] {
        sets(&mut rig, bea, key, widest);
    }
    rig.serve();
    rig.place();
    assert_eq!(rig.why(order), UNKNOWN, "a delegate's mark");
    mark(&mut rig);
    rig.home.put_setting(HIGH, Value::Int(1_000));
    rig.place();
    assert_eq!(rig.why(order), [words::FREE_MEMORY_UNKNOWN]);
    rig.home.put_setting(FLOOR, Value::Int(0));
    sets(&mut rig, bea, STALE_AFTER_MS, 3_600_000);
    rig.place();
    let stale = UNKNOWN.map(|word| (word, Some(STALE_AFTER_MS)));
    let node = rig.node_id;
    assert_eq!(reasons(&rig.state(order), node), stale);
    rig.home.clear_setting(STALE_AFTER_MS);
    rig.place();
    assert_eq!(rig.state(order), PLACED);
    assert_eq!(rig.serve_node().launched, [(order, 1)]);
    rig.home.put_setting(HIGH, Value::Int(900));
    rig.serve_node();
    let next = submit_to_node(&mut rig, "under a mark again");
    assert_eq!(rig.why(next), [words::PRESSURE_UNKNOWN]);
}

/// Load that rises, or a mark the Owner lowers, between the placing and the launch: the machine starts nothing and
/// touches nothing that runs, and the order goes on elsewhere with no try and no wait spent, even one not safe to
/// try again.
#[test]
fn post_assignment_load_spike_refuses_before_launch_without_consuming_retry() {
    let mut rig = marked();
    let (home, node) = (rig.home_id, rig.node_id);
    let never = words::NEVER_STARTED.as_str().to_string();
    let no_tries = Value::Map([(never, retry_entry(0, 60_000))].into());
    rig.home.put_setting(keys::RETRY, no_tries);
    let running = ScopeState::Running { cutoff_at: None };
    rig.scope
        .known()
        .runs
        .insert((node, id("already running")), running);
    rig.serve();
    for (pressure, free, lowered_mark, cause) in [
        (950, 900, None, words::PRESSURE_HIGH),
        (100, 50, None, words::FREE_MEMORY_LOW),
        (100, 900, Some(50), words::PRESSURE_HIGH),
    ] {
        rig.measured(Some(100), capacity(1_000, 900));
        let mut workload = pin(cause.as_str());
        workload.retry_safe = false;
        workload.request.memory_mib = 256;
        let order = order(&mut rig.home, &workload, world(), |o| {
            o.wishes.machine = Some(node)
        });
        rig.place();
        assert_eq!(rig.seen(order).placements[0].1.machine, node);
        rig.load(Some(pressure), capacity(1_000, free));
        if let Some(mark) = lowered_mark {
            rig.home.put_setting(HIGH, Value::Int(mark));
        }
        assert!(rig.serve_node().launched.is_empty());
        let ended = &rig.seen(order).attempts[0].1;
        assert!(ended.launch_not_asked);
        assert_eq!(ended.end, Some(end(cause, None, 0)));
        rig.place();
        let again = rig.seen(order);
        assert_eq!(again.state.state, OrderState::Placed { n: 2 });
        assert_eq!(again.placements[1].1.machine, home);
        assert!(again.state.tries_by_cause.is_empty() && again.state.retry_not_before.is_none());
    }
    for entry in ["launch", "stop", "signal"] {
        assert!(rig.scope.asked(entry, node).is_empty(), "{entry}");
    }
}

/// A machine's own marks stay its own, whoever ran its pass; a newer report counts once home published it, and a
/// machine that booted again once it served again.
#[test]
fn peer_isolation_unincorporated_report_mismatched_generation_and_wait_semantics() {
    let mut rig = fleet();
    let (home, node) = (rig.home_id, rig.node_id);
    rig.home.put_setting(HIGH, Value::Int(1_000));
    rig.serve();
    for (key, tight) in [(HIGH, 500), (FLOOR, 500), (STALE_AFTER_MS, 1_000)] {
        rig.home
            .put_setting_at(key, SettingPlace::Machine(home), Value::Int(tight));
    }
    rig.measured(Some(950), capacity(1_000, 300));
    rig.later(2_000);
    let order = submit_to_node(&mut rig, "home's own marks");
    assert_eq!(rig.state(order), PLACED);
    rig.home.put_setting(HIGH, Value::Int(900));
    rig.serve();

    rig.measured(Some(950), capacity(1_000, 500));
    rig.load(Some(100), capacity(1_000, 500));
    rig.sync();
    let order = submit_to_node(&mut rig, "reported, not published");
    assert_eq!(rig.why(order), [words::PRESSURE_HIGH]);
    rig.publish();
    rig.serve_node();
    (rig.boot, rig.seq) = (2, 0);
    rig.measured(Some(100), capacity(1_000, 500));
    rig.place();
    assert_eq!(rig.why(order), UNKNOWN, "the marks of the boot before");
    rig.serve_node();
    rig.place();
    assert_eq!(rig.state(order), PLACED);

    // An order that does not wait gives up, and a blocker that ends by itself still names when.
    rig.measured(Some(950), capacity(1_000, 500));
    let mut now = rig.asked("does not wait", node, world());
    now.wait = Wait::No;
    let now: OrderOutcome = rig.home.owner(verbs::ORDER_PLACE, &now, world());
    rig.place();
    assert!(matches!(rig.state(now.order), OrderState::GivenUp { .. }));
    let cutoff_at = Some(Moment(rig.home.now() + 25_000));
    let holder = ScopeState::Running { cutoff_at };
    rig.scope
        .known()
        .runs
        .insert((node, id("holds the memory")), holder);
    rig.scope.tell(node, |facts| facts.memory_free_mib = 100);
    rig.serve_node();
    let mut large = pin("large");
    large.request.memory_mib = 1_000;
    let large = order_on(&mut rig, &large);
    let OrderState::Open { earliest, .. } = rig.state(large) else {
        panic!()
    };
    assert_eq!(earliest, cutoff_at);
    assert_eq!(rig.why(large), [words::MEMORY_BUSY, words::PRESSURE_HIGH]);
}

fn order_on(rig: &mut Rig, pin: &WorkloadPin) -> Id {
    let node = rig.node_id;
    let order = order(&mut rig.home, pin, world(), |o| {
        o.limits.machines = vec![node]
    });
    rig.place();
    order
}

/// What a machine's own place holds binds that machine: a delegate's mark there closes it whatever the vault says,
/// also when another Owner ran its pass before home served at all.
#[test]
fn peer_local_machine_override_and_delegate_taint_survive_vault_reconciliation() {
    let mut rig = Rig::open();
    let node = rig.node_id;
    let gil = rig.home.let_in("Gil", None);
    let make_owner = core_gate::core_body::part_b::grant::MAKE_OWNER;
    let vault = core_vault::log::log_place();
    let made = rig
        .home
        .owner_answer(make_owner.clone(), &Holder::person(gil.person), vault);
    rig.home.done_or_confirmed(made, &make_owner);
    let powers = [Name::new("setting.set"), setting_key_power(&HIGH).unwrap()];
    for holder in [Holder::machine(node), Holder::person(gil.person)] {
        rig.home.give(holder, None, &powers, Reach::Vault);
    }
    rig.home.put_setting(HIGH, Value::Int(1_000));
    let at_home = SettingPlace::Machine(rig.home_id);
    rig.home.put_setting_at(HIGH, at_home, Value::Int(500));
    let gils_pass = |rig: &mut Rig| {
        rig.sync();
        let home = rig.scope.known().home.replace(node);
        let served = rig
            .node
            .call_signed(&gil.key, jobs::LOOP_SERVE, &(), world());
        done(served, &jobs::LOOP_SERVE);
        rig.scope.known().home = home;
        rig.sync();
    };
    gils_pass(&mut rig);
    rig.measured(Some(950), capacity(1_000, 500));
    let order = submit_to_node(&mut rig, "the vault's mark");
    assert_eq!(rig.state(order), PLACED);
    for (who, word) in [
        (Some(gil.key), words::PRESSURE_HIGH),
        (None, words::PRESSURE_UNKNOWN),
    ] {
        let own = SettingPlace::Machine(node);
        let set = rig.node.set_signed_at(who, HIGH, own, Value::Int(500));
        rig.node.done_or_confirmed(set, &Name::new("setting.set"));
        gils_pass(&mut rig);
        rig.measured(Some(700), capacity(1_000, 500));
        let order = submit_to_node(&mut rig, word.as_str());
        assert_eq!(rig.why(order), [word]);
    }
}

/// A placing made from a reading that changed meanwhile lands no part of itself; and the widest marks open a missing
/// figure, never a head that is late, dated ahead, another machine's or short of threads.
#[test]
fn stale_placing_evaluation_loses_on_concurrent_sample_update() {
    let mut rig = fleet();
    let node = rig.node_id;
    rig.measured(None, None);
    for (key, widest) in [(HIGH, 1_000), (FLOOR, 0)] {
        rig.home.put_setting(key, Value::Int(widest));
    }
    rig.serve_node();
    let mut two = pin("two threads");
    two.request.threads = 2;
    let one = order(&mut rig.home, &two, world(), |o| {
        o.limits.machines = vec![node]
    });
    let (who, now) = (pack_holder(&PACK), rig.home.now());
    let rows = rig.home.rows_and_reopen();
    let head = RowKey::by_id(HEAD, node);
    let seeded = |change: &dyn Fn(&mut Snapshot)| {
        let mut batch = Batch::new();
        for (key, row) in rows.iter().filter(|(key, _)| key.table.is_under(&PACK)) {
            let mut body = row.body.clone();
            if *key == head {
                let mut told: Snapshot = row.read_in_form().unwrap();
                change(&mut told);
                body = Draft::in_form(key.clone(), HEAD, row.place, &told)
                    .unwrap()
                    .body;
            }
            batch = batch.put(Draft::new(key.clone(), row.kind.clone(), row.place, body));
        }
        let mut rows = Rows::new([]);
        rows.who = node;
        rows.apply(batch).unwrap();
        rows.at = now;
        rows
    };
    let not_ready = |key| [(words::MACHINE_NOT_READY, key)];
    let bad: [&dyn Fn(&mut Snapshot); 3] = [
        &|told| told.stamp.machine = id("another"),
        &|told| told.stamp.at = Moment(now + 30_000),
        &|told| told.load.threads = capacity(16, 0),
    ];
    for change in bad {
        let mut rows = seeded(change);
        let placed: PassReport = rows.run(who, world(), jobs::LOOP_PLACE, &());
        assert!(placed.placed.is_empty());
        let read = OrderRef { order: one };
        let seen: OrderSeen = rows.run(who, world(), verbs::ORDER_READ, &read);
        assert_eq!(reasons(&seen.state.state, node), not_ready(None));
    }

    let mut rows = seeded(&|_| {});
    let stale = rows.call(who, world(), jobs::LOOP_PLACE, &()).unwrap();
    assert_eq!(decode::<PassReport>(&stale.output).placed, [(one, 1, node)]);
    let mut spike = rig.sample(&[]);
    spike.load.pressure = Some(980);
    let spike = Draft::in_form(RowKey::by_id(PENDING, node), PENDING, world(), &spike).unwrap();
    rows.apply(Batch::new().put(spike)).unwrap();
    assert!(rows.apply(stale.batch).is_err());

    rig.later(61_000);
    rig.place();
    let late = reasons(&rig.state(one), node);
    assert_eq!(late, not_ready(Some(STALE_AFTER_MS)));
}

fn observed<'a>(snapshot: Option<&'a Snapshot>, pending: Option<&'a Sample>) -> Observations<'a> {
    Observations {
        snapshot,
        pending,
        reading_required: true,
        policy_paired: true,
        expected_generation: Some(Generation {
            membership: 1,
            boot: 1,
        }),
    }
}

#[test]
fn missing_or_conflicting_readings_need_verified_waivers() {
    use VerifiedMark::{Default, Owner, Unproved};
    let machine = id("card");
    let defaults = EffectiveMarks::defaults();
    let marks = |high, floor| EffectiveMarks {
        pressure_high_permille: high,
        free_floor_permille: floor,
        stale_after_ms: Default(60_000),
    };
    let checked = |sample: Option<&Snapshot>, pending: Option<&Sample>, marks| {
        admission::check(machine, &observed(sample, pending), &marks, Moment(2_000))
    };
    let reasons = |sample: Option<&Snapshot>, pending: Option<&Sample>, marks| {
        checked(sample, pending, marks)
            .into_iter()
            .map(|b| b.word)
            .collect::<Vec<_>>()
    };
    let limits = marks(Owner(900), Owner(100));
    let starved = snapshot(Some(1_000), capacity(1_000, 0));
    for sample in [Some(&starved), None] {
        assert!(checked(sample, None, defaults).is_empty());
        assert_eq!(checked(sample, None, limits).len(), 2);
    }
    assert_eq!(
        reasons(None, None, marks(Default(1_000), Default(0))),
        UNKNOWN
    );
    assert_eq!(
        reasons(None, None, marks(Owner(1_000), Default(100))),
        [words::FREE_MEMORY_UNKNOWN]
    );
    let open = marks(Owner(1_500), Owner(0));
    assert!(checked(None, None, open).is_empty());
    let stale = EffectiveMarks {
        stale_after_ms: Unproved,
        ..open
    };
    assert_eq!(reasons(None, None, stale), UNKNOWN);
    assert_eq!(checked(None, None, stale)[0].key, Some(STALE_AFTER_MS));

    let total = u64::MAX / 10;
    for (free, expected) in [
        (total / 10, vec![words::FREE_MEMORY_LOW]),
        (total / 10 + 1, vec![]),
    ] {
        let mut sample = snapshot(Some(0), capacity(total, free));
        sample.load.ram.as_mut().unwrap().leased = total;
        sample.load.unheld_mib = Some(0);
        sample.load.load_milli = Some(99_999);
        assert_eq!(reasons(Some(&sample), None, limits), expected);
    }

    let head = snapshot(Some(100), capacity(1_000, 500));
    let mut stamp = head.stamp.clone();
    stamp.seq = 2;
    stamp.at = Moment(2_000);
    let pending = Sample {
        stamp,
        load: snapshot(Some(950), None).load,
        probes: vec![],
    };
    assert_eq!(
        reasons(Some(&head), Some(&pending), limits),
        [words::PRESSURE_HIGH, words::FREE_MEMORY_UNKNOWN]
    );
}

proptest::proptest! {
    #[test]
    fn admission_check_matches_widened_spec_across_thresholds_and_readings(
        pressure in 0u32..=1200, total in 0u64..=100_000, free in 0u64..=110_000,
        high in 0u64..=1200, floor in 0u64..=1200, owners in proptest::bool::ANY,
        wide in proptest::prelude::any::<u64>(),
    ) {
        for (total, free) in [(total, free), (wide, wide / 10), (wide, wide / 10 + 1)] {
            let snapshot = snapshot(Some(pressure), capacity(total, free));
            let machine = snapshot.stamp.machine;
            let mark = |value| if owners { VerifiedMark::Owner(value) } else { VerifiedMark::Default(value) };
            let marks = EffectiveMarks {
                pressure_high_permille: mark(high),
                free_floor_permille: mark(floor),
                stale_after_ms: VerifiedMark::Default(60_000),
            };
            let seen = observed(Some(&snapshot), None);
            let mut expected = Vec::new();
            if !(owners && high >= 1_000) {
                if pressure > 1_000 { expected.push(words::PRESSURE_UNKNOWN); }
                else if u64::from(pressure) > high { expected.push(words::PRESSURE_HIGH); }
            }
            if !(owners && floor == 0) {
                if total == 0 || free > total { expected.push(words::FREE_MEMORY_UNKNOWN); }
                else if u128::from(free) * 1_000 < u128::from(total) * u128::from(floor) { expected.push(words::FREE_MEMORY_LOW); }
            }
            let blocked = admission::check(machine, &seen, &marks, Moment(1_000));
            proptest::prop_assert!(blocked.iter().all(|one| one.machine == Some(machine) && clearing(&one.word) == Clearing::Standing));
            proptest::prop_assert_eq!(blocked.into_iter().map(|one| one.word).collect::<Vec<_>>(), expected);
        }
    }
}
