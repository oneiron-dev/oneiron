//! Where an order would run, asked without placing it: the answer beside what the placing loop does with real orders
//! on the same rows, and beside what its reader may know of.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_grant::{Reach, words::MISSING_POWER};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::{Answer, VerbDecl};
use laboratory::*;
use pack_gpu_jobs::fleet::REPORT;
use pack_gpu_jobs::fleet::admission::READER_BOUND;
use pack_gpu_jobs::fleet::disk::BOUND;
use pack_gpu_jobs::fleet::pick::{Candidate, Capabilities, Locality, PICK, PickAsk, PickSeen};
use pack_gpu_jobs::fleet::snapshot::{Disk, Probe, Sample, State};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{PACK, blocker, declaration, jobs, keys, verbs, words};
use proofs_host::calling_pack::{self, Called};
use proofs_host::{decode, done, refused};
use proptest::prelude::*;
use proptest::sample::subsequence;

/// Long after every row that is old.
const NOW: Moment = Moment(10_000_000);
/// When the work that others run on a machine ends.
const ENDS: Moment = Moment(NOW.0 + 5_000);
/// The role of an order that only an open lane takes.
const ROLE: &str = "training";
const STRENGTHS: [Name; 2] = [Name::new("training"), Name::new("video")];

fn owner() -> Holder {
    Holder::person(id("owner"))
}

fn nth(n: usize) -> Id {
    id(&format!("machine {n}"))
}

// ---- the fleets and the questions ----

type Change<T> = (&'static str, fn(&mut T));

/// What moves a machine in the rule's order, or tells whose it is.
const DIFFERS: &[Change<Machine>] = &[
    ("for builds", |m| m.offer.roles.push("builds".into())),
    ("for experiments", |m| {
        m.offer.roles.push("experiments".into())
    }),
    ("for the rest", |m| m.offer.roles.push("spill".into())),
    ("for training", |m| m.offer.roles.push(ROLE.into())),
    ("a cache", |m| m.offer.facts.warm.push("cache".into())),
    ("a third card", |m| {
        m.offer.facts.devices.push(card("gpu2", None))
    }),
    ("half its threads", |m| m.offer.facts.threads_free = 8),
    ("half its memory", |m| {
        m.offer.facts.memory_free_mib = 32_000
    }),
    ("a provider's box", |m| m.boxed = true),
    ("a box by its offer", |m| m.offer.rented = Some(id("box"))),
];

/// What closes a machine to some question, or to every one.
const LACKS: &[Change<Machine>] = &[
    ("no offer", |m| m.offers = false),
    ("an old offer", |m| m.offer.seen_at = Moment(1)),
    ("not ready", |m| m.offer.facts.ready = false),
    ("off", |m| m.offer.execution = Name::new("off")),
    ("draining", |m| m.offer.execution = Name::new("draining")),
    ("resumable only", |m| {
        m.offer.accepts = Name::new("resumable_only")
    }),
    ("no bounds", |m| m.offer.facts.bounds.clear()),
    ("a closed lane", |m| m.acks = false),
    ("a start refused", |m| m.refused = Some(ENDS)),
    ("threads kept free", |m| m.offer.keep_free.threads = 12),
    ("four threads", |m| m.offer.facts.threads_total = 4),
    ("little memory", |m| m.offer.facts.memory_free_mib = 100),
    ("little disk", |m| m.offer.facts.disk_free_mib = 60),
    ("no totals", |m| {
        m.offer.facts.threads_total = 0;
        m.offer.facts.memory_total_mib = 0;
    }),
    ("another's work", |m| {
        let (key, cutoff_at) = (id("another's"), Some(ENDS));
        m.offer.facts.running.push(RunningHere { key, cutoff_at });
        m.offer.facts.threads_free = 1;
        for card in &mut m.offer.facts.devices {
            (card.held_by, card.busy_until) = (Some(key), cutoff_at);
        }
    }),
    ("no card", |m| m.offer.facts.devices.clear()),
    ("small cards", |m| {
        for card in &mut m.offer.facts.devices {
            card.memory_mib = 8_000;
        }
    }),
    ("no weights", |m| m.trees.clear()),
    ("weights elsewhere", |m| m.trees = vec![("b", "weights")]),
    ("no report", |m| m.reports = false),
    ("a load reader", |m| m.offer.facts.bounds.push(READER_BOUND)),
    ("no marks", |m| m.marks = false),
    ("an old report", |m| m.report.stamp.at = Moment(1)),
    ("no memory read", |m| m.report.load.ram = None),
    ("no threads read", |m| m.report.load.threads = None),
    ("no pressure read", |m| m.report.load.pressure = None),
    ("under pressure", |m| m.report.load.pressure = Some(950)),
    ("one strength", |m| drop(m.report.load.strengths.pop())),
    ("no strength", |m| m.report.load.strengths.clear()),
    ("no disk in a", |m| unmap(m, "a")),
    ("no disk in b", |m| unmap(m, "b")),
    ("small disks", |m| {
        disks(m, State::Known(reading(200, 90), false))
    }),
    ("no disk read", |m| disks(m, State::Timeout)),
];

fn unmap(machine: &mut Machine, lane: &str) {
    let stays = |disk: &Disk| disk.mount.lane != facet(lane);
    machine.report.places.retain(stays);
}

fn disks(machine: &mut Machine, state: State) {
    let disks = machine.report.places.iter_mut();
    disks.for_each(|disk| disk.state = state.clone());
}

/// What a question asks beside the workload, each as an idle machine takes it.
const ASKS: &[Change<PickAsk>] = &[
    ("less", |ask| ask.request = Some(Request::default())),
    ("a large card", |ask| ask.request = Some(one_card(10_000))),
    ("the second card", |ask| {
        ask.request = Some(one_card(0));
        ask.devices = vec!["gpu1".into()];
    }),
    ("a whole machine", |ask| {
        ask.request.get_or_insert_with(most).whole_machine = true;
    }),
    ("a wish", |ask| ask.wishes.machine = Some(nth(1))),
    ("weights", |ask| wants(ask, "weights", false)),
    ("a cache", |ask| wants(ask, "cache", true)),
    ("a role", |ask| ask.wishes.role = ROLE.into()),
    ("all strengths", |ask| {
        ask.capabilities = Capabilities::All(STRENGTHS.into())
    }),
    ("any strength", |ask| {
        ask.capabilities = Capabilities::Any(STRENGTHS.into())
    }),
    ("two avoided", |ask| ask.avoid = vec![nth(0), nth(2)]),
    ("at home", |ask| ask.locality = Locality::Home),
    ("in the cloud", |ask| ask.locality = Locality::Cloud),
];

fn wants(ask: &mut PickAsk, name: &str, is_cache: bool) {
    let name = name.into();
    ask.wishes.warm.push(WarmInput { name, is_cache });
}

/// The most that an order of the workload may ask, and what one asks that names nothing.
fn most() -> Request {
    let card = DeviceClaim {
        kind: Name::new("gpu"),
        count: 2,
        memory_mib: 0,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    };
    Request {
        threads: 8,
        memory_mib: 2_048,
        disk_mib: 50,
        devices: vec![card],
        ..Request::default()
    }
}

fn one_card(memory_mib: u64) -> Request {
    let mut request = most();
    (request.devices[0].count, request.devices[0].memory_mib) = (1, memory_mib);
    request
}

/// The question that names nothing beside the workload, answered on one page.
fn plain(workload: Id) -> PickAsk {
    PickAsk {
        workload,
        request: None,
        wishes: Wishes::default(),
        capabilities: Capabilities::All(Vec::new()),
        machine: None,
        devices: Vec::new(),
        avoid: Vec::new(),
        locality: Locality::Any,
        offset: 0,
        limit: u32::MAX,
    }
}

/// A fleet, and a question to it.
#[derive(Clone, Debug, Default)]
struct Case {
    fleet: Vec<Vec<Change<Machine>>>,
    asked: Vec<Change<PickAsk>>,
    /// The workload names a disk, which a lease binds. Else the one figure of the machine bears its bytes.
    names_disk: bool,
    /// The workload was pinned at a place inside the one of the question.
    inside: bool,
    /// Each machine that took it has an order before, with a lease on its disk.
    leased: bool,
    /// Nobody set a mark of a machine's load, or how many options a slot lists. Else each is set.
    unset: bool,
}

fn cases() -> impl Strategy<Value = Case> {
    let machine = (subsequence(DIFFERS, 0..=3), subsequence(LACKS, 0..=2));
    let machine = machine.prop_map(|(differs, lacks)| [differs, lacks].concat());
    let fleet = prop::collection::vec(machine, 1..=8);
    let asked = (fleet, subsequence(ASKS, 0..=3), any::<[bool; 4]>());
    asked.prop_map(|(fleet, asked, [names_disk, inside, leased, unset])| Case {
        fleet,
        asked,
        names_disk,
        inside,
        leased,
        unset,
    })
}

/// It is switched off and lacks nothing else: an order that may run on it too is not given up, and tells every reason.
fn asleep() -> Machine {
    let mut machine = awake(id("asleep"));
    machine.offer.execution = Name::new("off");
    machine
}

/// A machine that takes whatever a question here asks.
fn awake(machine: Id) -> Machine {
    let mut machine = Machine::idle(machine, NOW);
    machine.report.load.strengths = STRENGTHS.into();
    machine.trees = vec![("a", "weights")];
    machine
}

impl Case {
    fn machines(&self) -> Vec<Machine> {
        let made = self.fleet.iter().enumerate().map(|(n, changes)| {
            let mut machine = awake(nth(n));
            changes.iter().for_each(|(_, change)| change(&mut machine));
            machine
        });
        made.chain([asleep()]).collect()
    }

    /// The rows of `machines`, and the question to them.
    fn told(&self, machines: &[Machine]) -> (Rows, PickAsk) {
        let mut rows = Rows::new([]);
        (rows.at, rows.known) = (NOW.0, Some((id("home"), id("owner"))));
        if !self.unset {
            rows.settings.extend([
                (keys::MACHINE_PRESSURE_HIGH_PERMILLE, Value::Int(900)),
                (keys::MACHINE_FREE_FLOOR_PERMILLE, Value::Int(100)),
                (keys::PLACE_OPTIONS_MAX, Value::Int(6)),
            ]);
        }
        machines.iter().for_each(|machine| rows.tell(machine));
        rows.who = id("home");
        if self.leased {
            let request = Request {
                disk_mib: 50,
                ..Request::default()
            };
            let before = pinned(&mut rows, request, true, facet("a"));
            let each = machines.iter().map(|machine| vec![machine.id()]);
            placed(&mut rows, &plain(before), each);
        }
        let project = match self.inside {
            true => Axis::One(id("project")),
            false => Axis::Whole,
        };
        let at = Place {
            project,
            ..facet("a")
        };
        let workload = pinned(&mut rows, most(), self.names_disk, at);
        let lane = |machine: &Machine| {
            let lane = format!("{}/{ROLE}", machine.id().to_hex());
            (lane, Value::List(vec![Value::Text(workload.to_hex())]))
        };
        let lanes = machines.iter().map(lane).collect();
        let roles = vec![Value::Text(ROLE.into())];
        rows.settings.extend([
            (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
            (keys::MACHINE_WORK_ROLES, Value::List(roles)),
            (keys::LANE_ENTRIES, Value::Map(lanes)),
            // A decider is there to be asked, for whoever would.
            (keys::DECIDE_FILLED_BY, Value::Text(STAND_IN.to_string())),
        ]);
        let mut ask = plain(workload);
        self.asked.iter().for_each(|(_, change)| change(&mut ask));
        (rows, ask)
    }
}

fn pinned(rows: &mut Rows, request: Request, names_disk: bool, at: Place) -> Id {
    let require = names_disk.then_some(BOUND).into_iter().collect();
    let workload = WorkloadPin {
        request,
        require,
        ..pin("the workload")
    };
    let pinned: WorkloadRef = rows.run(owner(), at, verbs::WORKLOAD_PIN, &workload);
    pinned.workload
}

/// The answer: an output, and nothing else that an act can leave behind. Whoever asks a port fails the test.
fn pick(rows: &Rows, who: Holder, ask: &PickAsk) -> PickSeen {
    let answer = rows.call(who, facet("a"), PICK, ask).unwrap();
    let output = answer.output.clone();
    let left = Answer::default();
    assert_eq!(answer, Answer { output, ..left });
    decode(&answer.output)
}

/// The question as real orders, one for each list of the machines it may run on, after one pass of the placing loop.
fn placed(
    rows: &mut Rows,
    ask: &PickAsk,
    limits: impl IntoIterator<Item = Vec<Id>>,
) -> Vec<OrderSeen> {
    // No decider answers on rows alone: the loop goes by the rule.
    rows.settings.remove(&keys::DECIDE_FILLED_BY);
    let mut orders = Vec::new();
    for machines in limits {
        let limits = Limits {
            machines,
            devices: ask.devices.clone(),
            caps: Vec::new(),
        };
        let order = PlaceArgs {
            request: ask.request.clone(),
            limits,
            wishes: ask.wishes.clone(),
            ..order_of(ask.workload)
        };
        let placed: OrderOutcome = rows.run(owner(), facet("a"), verbs::ORDER_PLACE, &order);
        orders.push(placed.order);
        // A pass takes the older order first.
        rows.at += 1;
    }
    let _: PassReport = rows.run(pack_holder(&PACK), world(), jobs::LOOP_PLACE, &());
    let read = |order| rows.run(owner(), facet("a"), verbs::ORDER_READ, &OrderRef { order });
    orders.into_iter().map(read).collect()
}

// ---- the choice ----

/// What the answer should tell of `one`, by what became of an order for it alone: every reason of the loop's, then
/// the question's own.
fn candidate(ask: &PickAsk, one: &Machine, order: &OrderState) -> Candidate {
    let machine = one.id();
    let mut blocked = match order {
        OrderState::Placed { .. } => Vec::new(),
        OrderState::Open { blocked, .. } => blocked.clone(),
        ended => panic!("the order waits for a machine that is off: {ended:?}"),
    };
    blocked.retain(|why| why.machine == Some(machine));
    let rented = one.boxed || (one.offers && one.offer.rented.is_some());
    let elsewhere = match ask.locality {
        Locality::Any => false,
        Locality::Home => rented,
        Locality::Cloud => !rented,
    };
    let strong = |name: &Name| one.report.load.strengths.contains(name);
    let (asks, able) = match &ask.capabilities {
        Capabilities::All(names) => (!names.is_empty(), names.iter().all(strong)),
        Capabilities::Any(names) => (!names.is_empty(), names.iter().any(strong)),
    };
    let left_out = elsewhere || ask.avoid.contains(&machine) || (asks && one.reports && !able);
    let unknown = asks && !one.reports;
    for (applies, word) in [
        (left_out, words::NOT_THIS_MACHINE),
        (unknown, words::MACHINE_NOT_READY),
    ] {
        let why = blocker::because(word, Some(machine));
        if applies && !blocked.contains(&why) {
            blocked.push(why);
        }
    }
    Candidate {
        machine,
        blocked,
        offered_at: one.offers.then_some(one.offer.seen_at),
        sampled_at: one.reports.then_some(one.report.stamp.at),
    }
}

/// Holds the answer to a question against what the placing loop does with orders that ask the same.
fn check(case: &Case) -> PickSeen {
    let (machines, off) = (case.machines(), asleep().id());
    let (rows, ask) = case.told(&machines);
    let whole = pick(&rows, owner(), &ask);
    let (first, rest) = whole.candidates.split_at(whole.fits as usize);

    // The ones that fit, as the loop takes them: its choice of all, then of all but that one, and so on.
    let line: Vec<Id> = first.iter().map(|one| one.machine).collect();
    let left = (0..line.len()).map(|n| [&line[n..], &[off]].concat());
    let orders = placed(&mut rows.copy(), &ask, left);
    let taken: Vec<&PlacementRow> = orders.iter().map(|one| &one.placements[0].1).collect();
    assert!(taken.iter().map(|one| &one.machine).eq(&line));
    let choice = taken.first().map(|one| &one.placed);
    assert_eq!(whole.default.as_ref(), choice);
    assert!(rest.is_sorted_by_key(|one| one.machine));

    // Every machine that offers or was measured, each once.
    let known = machines.iter().filter(|one| one.offers || one.reports);
    let known: Vec<&Machine> = known.collect();
    let alone = known.iter().map(|one| vec![one.id(), off]);
    let orders = placed(&mut rows.copy(), &ask, alone);
    let each = known.iter().zip(&orders);
    let mut told: Vec<Candidate> = each
        .map(|(one, order)| candidate(&ask, one, &order.state.state))
        .collect();
    told.sort_by_key(|one| (!one.blocked.is_empty(), one.machine));
    let mut first = first.to_vec();
    first.sort_by_key(|one| one.machine);
    assert_eq!([&first[..], rest].concat(), told);

    check_parts(&rows, &ask, &whole);
    whole
}

/// Each page is its part of the whole answer, and a machine that is named is answered alone, as it stands there.
fn check_parts(rows: &Rows, ask: &PickAsk, whole: &PickSeen) {
    assert_eq!(whole.count as usize, whole.candidates.len());
    let limit = 3;
    for offset in (0..=whole.count).step_by(3) {
        let page = whole.candidates.iter().skip(offset as usize).take(3);
        let expected = PickSeen {
            candidates: page.cloned().collect(),
            ..whole.clone()
        };
        let part = PickAsk {
            offset,
            limit,
            ..ask.clone()
        };
        assert_eq!(pick(rows, owner(), &part), expected);
    }
    // One of which nothing is known is not ready.
    let machine = id("nowhere");
    let nowhere = Candidate {
        machine,
        blocked: vec![blocker::because(words::MACHINE_NOT_READY, Some(machine))],
        offered_at: None,
        sampled_at: None,
    };
    for one in whole.candidates.iter().chain([&nowhere]) {
        let mut named = ask.clone();
        named.machine = Some(one.machine);
        let named = pick(rows, owner(), &named);
        let fits = one.blocked.is_empty();
        assert_eq!(named.candidates, [one.clone()]);
        assert_eq!((named.count, named.fits), (1, u32::from(fits)));
        assert_eq!(named.default.is_some(), fits);
    }
}

fn config(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// Whatever is asked of whatever fleet, the answer is what the placing loop would do, to the last reason.
#[test]
fn dry_choice_matches_rule() {
    proptest!(config(96), |(case in cases())| {
        check(&case);
    });

    // Of eight that are alike each is told, though the slot holds six, and the lowest id is first.
    let mut case = Case {
        fleet: vec![Vec::new(); 8],
        ..Case::default()
    };
    let alike = check(&case);
    let default = alike.default.unwrap();
    assert_eq!((alike.fits, default.options.len()), (8, 6));
    assert!(alike.candidates[..8].is_sorted_by_key(|one| one.machine));
    // Where nobody set how many it holds, the slot lists every one of them.
    case.unset = true;
    assert_eq!(check(&case).default.unwrap().options.len(), 8);
    case.unset = false;

    // What nobody measured is not spare, and a strength that nobody reported is not there.
    let lacks = |name: &str| *LACKS.iter().find(|(own, _)| *own == name).unwrap();
    let unread = ["no memory read", "no threads read", "no pressure read"];
    let mut fleet = unread.map(|name| vec![lacks(name)]).to_vec();
    fleet.push(vec![lacks("an old report")]);
    fleet.push(vec![lacks("no report"), lacks("a load reader")]);
    case.fleet = fleet;
    assert_eq!(check(&case).fits, 0);
    case.fleet = vec![vec![lacks("no report")]];
    assert_eq!(check(&case).fits, 1);
    let strengths = ASKS.iter().filter(|(name, _)| name.contains("strength"));
    for asks in strengths {
        case.asked = vec![*asks];
        assert_eq!(check(&case).fits, 0);
    }

    // Only of a workload pinned here that stands, and within what its pin allows.
    let (mut rows, ask) = Case::default().told(&[]);
    let mut above = ask.clone();
    above.request = Some(Request {
        threads: 9,
        ..most()
    });
    let refused = |rows: &Rows, ask: &PickAsk, at: Place| {
        let refused = rows.call(owner(), at, PICK, ask).unwrap_err();
        refused.word
    };
    let (a, b) = (facet("a"), facet("b"));
    assert_eq!(refused(&rows, &above, a), words::REQUEST_ABOVE_WORKLOAD);
    assert_eq!(refused(&rows, &ask, b), words::NO_SUCH_WORKLOAD);
    let workload = ask.workload;
    let gone = WorkloadRef { workload };
    let _: WorkloadRef = rows.run(owner(), a, verbs::WORKLOAD_WITHDRAW, &gone);
    assert_eq!(refused(&rows, &ask, a), words::WORKLOAD_WITHDRAWN);

    let read = [
        "gpu.machine.pick",
        "gpu.form.pick_ask",
        "gpu.form.pick_seen",
    ];
    let [verb, asked, seen] = read.map(Name::new);
    let read = VerbDecl::read(verb, asked, seen);
    assert!(declaration().verbs.contains(&read));
}

// ---- who is told of which machine ----

/// Whoever is not the Owner in a call of his own is told what the Owner would be if the machines with no disk in the
/// place of the call were not there, less the moments that are read off the work of others.
fn check_cut(case: &Case) {
    let mut machines = case.machines();
    let (mut rows, ask) = case.told(&machines);
    let named = machines.iter().map(|one| Some(one.id()));
    let named: Vec<Option<Id>> = named.chain([Some(id("nowhere")), None]).collect();
    machines.retain(|one| {
        let mut disks = one.report.places.iter();
        one.reports && disks.any(|disk| disk.mount.lane == facet("a"))
    });
    let (cut, _) = case.told(&machines);
    for machine in named {
        let mut ask = ask.clone();
        ask.machine = machine;
        let mut expected = pick(&cut, owner(), &ask);
        let told = expected.candidates.iter_mut();
        let reasons = told.flat_map(|one| &mut one.blocked);
        reasons.for_each(|why| why.clears_at = None);
        rows.relayed = false;
        let member = Holder::person(id("member"));
        assert_eq!(pick(&rows, member, &ask), expected);
        rows.relayed = true;
        assert_eq!(pick(&rows, owner(), &ask), expected);
    }
}

/// The reasons and the choice speak of no machine that the caller may not know of. Through the Gate the read needs its
/// own power, leaves no row and asks no decider; the order placed after it goes where it said.
#[test]
fn blocked_reasons_are_scoped() {
    proptest!(config(64), |(case in cases())| {
        check_cut(&case);
    });

    let mut rig = Rig::of(vault_with_a_caller_of(PICK));
    let (a, home, node) = (facet("a"), rig.home_id, rig.node_id);
    let decider = Value::Text(STAND_IN.to_string());
    rig.home.put_setting(keys::DECIDE_FILLED_BY, decider);
    rig.serve();
    let probe = Probe {
        mount: scratch("a"),
        elapsed_ms: 1,
        result: None,
    };
    let sample = Sample {
        probes: vec![probe],
        ..rig.sample(&[])
    };
    done(rig.node.as_this_machine(REPORT, &sample, world()), &REPORT);
    rig.publish();
    let workload = pin("asked about");
    let WorkloadRef { workload } = rig.home.owner(verbs::WORKLOAD_PIN, &workload, a);
    let ask = plain(workload);
    let bea = rig.home.let_in("Bea", Some(a));
    let closed = refused(rig.home.call_as(&bea.key, PICK, &ask, a));
    assert_eq!(closed.word, MISSING_POWER);
    let holder = Holder::person(bea.person);
    rig.home.give(holder, None, &[PICK], Reach::At(a));

    let rows = |rig: &mut Rig| {
        let mut rows = rig.home.rows_and_reopen();
        rows.retain(|(key, _)| key.table.is_under(&PACK));
        rows
    };
    let before = rows(&mut rig);
    let whole: PickSeen = rig.home.owner(PICK, &ask, a);
    let hers: PickSeen = rig.home.done_by(Some(bea.key), PICK, &ask, a);
    let relayed: Called = rig.home.owner(calling_pack::CALL, &ask, a);
    assert!(rows(&mut rig) == before);
    assert!(rig.scope.known().options.is_empty());
    let mut both = [home, node];
    both.sort();
    let told = |seen: &PickSeen| -> Vec<Id> {
        let fits = &seen.candidates[..seen.fits as usize];
        fits.iter().map(|one| one.machine).collect()
    };
    assert_eq!((told(&whole), whole.count), (both.to_vec(), 2));
    assert_eq!((told(&hers), hers.count), (vec![node], 1));
    assert_eq!(hers.default.as_ref().unwrap().options, [node.to_hex()]);
    assert_eq!(decode::<PickSeen>(&relayed.done.unwrap()), hers);

    let default = whole.default.unwrap();
    let placed: OrderOutcome = rig.home.owner(verbs::ORDER_PLACE, &order_of(workload), a);
    rig.place();
    let taken = rig.seen(placed.order).placements[0].1.machine;
    assert_eq!(taken.to_hex(), default.pick);
    assert_eq!(rig.scope.known().options, [default.options]);
}
