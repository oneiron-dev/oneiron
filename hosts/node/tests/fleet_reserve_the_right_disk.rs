//! Bytes are promised once, on the volume that takes them. The storage reads, the assessment, the placing loop and
//! the journal of the machine that starts the payload judge with one plan.

use core_base::{Id, Purpose};
use core_grant::Reach;
use core_machine::MachineId;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_secret::{KeyHandle, Keystore};
use host_node::outside::job_journal::volume::{START_ON_VOLUME, Selection, Volumes};
use host_node::outside::job_journal::{
    Environment, Error, Facts, Journal, Probe as Unit, Record, Request as Job, Resource, START,
    State as JobState, UnitManager, committed,
};
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::disk::{
    self, Ask, COLD, FAST, Leases, Plan, SCRATCH, Spot, Verdict, Why,
};
use pack_gpu_jobs::fleet::snapshot::{Capacity, Disk, Load, Mount, Probe, Reading, Sample, Stamp};
use pack_gpu_jobs::fleet::{self, INVENTORY, REPORT, Snapshot};
use pack_gpu_jobs::forms::{
    End, KeepFree, Limits, NETWORK_NONE, OfferRow, OrderClass, OrderOutcome, OrderRef, OrderRow,
    OrderSeen, OrderState, PassReport, PlaceArgs, REQUIRE_DEFAULT, Request, RunningHere,
    ScopeFacts, ScopeKey, ScopeLaunch, ScopeState, Wait, Wishes, WorkloadPin, WorkloadRef,
    names as form,
};
use pack_gpu_jobs::{body, declaration, jobs, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tempfile::{NamedTempFile, TempDir};

const MIB: u64 = 1024 * 1024;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.right_disk"), &[name.as_bytes()])
}

fn world(name: &str) -> Place {
    Place::whole_world(id(name))
}

fn enc<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

/// A place of the lane `a` as its machine measures it: `free` of 1000 MiB. The rig reserves 100 on every place.
fn probe(name: &str, role: Name, volume: &str, free: u64) -> Probe {
    Probe {
        mount: Mount {
            id: id(name),
            role,
            volume: id(volume),
            lane: world("a"),
            floor: 0,
            booked: 0,
            quota: None,
        },
        elapsed_ms: 1,
        result: Some(Reading {
            total: 1_000,
            free,
            used: 1_000 - free,
            folders: Vec::new(),
        }),
    }
}

// ---- The scope of the one machine, as a test has it ----

const SCOPE: Name = Name::new("disk-scope");
const SCOPE_FORM: Name = Name::new("disk-scope.form");
const SCOPE_ROWS: Name = Name::new("disk-scope.rows");

#[derive(Default)]
struct Scope {
    machine: Option<Id>,
    disk_free_mib: u64,
    running: Vec<Id>,
    ended: Vec<Id>,
    launches: Vec<ScopeLaunch>,
}

impl Scope {
    fn facts(&self) -> ScopeFacts {
        let run = |key: &Id| RunningHere {
            key: *key,
            cutoff_at: None,
        };
        ScopeFacts {
            machine: self.machine.expect("the rig names the machine"),
            scopes: vec![SCOPE_FORM],
            bounds: [
                REQUIRE_DEFAULT,
                scope_bounds::MINIMUM_CONTRACT,
                &[disk::BOUND],
            ]
            .concat(),
            tools: Vec::new(),
            warm: Vec::new(),
            devices: Vec::new(),
            threads_total: 16,
            threads_free: 16,
            memory_total_mib: 64_000,
            memory_free_mib: 64_000,
            disk_free_mib: self.disk_free_mib,
            running: self.running.iter().map(run).collect(),
            ended: self.ended.clone(),
            ready: true,
            drained_since: None,
        }
    }

    fn state(&self, key: Id) -> ScopeState {
        if self.running.contains(&key) {
            return ScopeState::Running { cutoff_at: None };
        }
        if self.ended.contains(&key) {
            let end = End {
                cause: words::EXITED,
                occupied_ms: 5,
                exit: Some(0),
                checkpoint: None,
            };
            let outputs = Vec::new();
            return ScopeState::Ended { end, outputs };
        }
        ScopeState::NotKnown
    }

    fn end(&mut self, key: Id) {
        self.running.retain(|running| *running != key);
        self.ended.push(key);
    }
}

struct ScopeBody {
    declared: Declaration,
    scope: Arc<Mutex<Scope>>,
}

fn last(name: &Name) -> &str {
    name.as_str().rsplit('.').next().unwrap()
}

fn scope_pack(scope: &Arc<Mutex<Scope>>) -> (Declaration, ScopeBody) {
    let entry = |op: &Name| Name::parse(&format!("{SCOPE}.{}", last(op))).unwrap();
    let read = |op: Name, input, output| {
        VerbDecl::read(entry(&op), input, output).filling(ports::SCOPE, op)
    };
    let write = |op: Name, input| {
        let (output, class) = (form::SCOPE_STATE, classes::REVERSIBLE_WORK);
        let rows = &[SCOPE_ROWS];
        VerbDecl::write(entry(&op), input, output, class, Undo::Unstated, rows)
            .filling(ports::SCOPE, op)
    };
    let mut d = Declaration::new(SCOPE, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: SCOPE_ROWS,
        guarded: false,
    }];
    d.verbs = vec![
        read(ports::SCOPE_DESCRIBE, form::NOTHING, form::SCOPE_FACTS),
        write(ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH),
        write(ports::SCOPE_STOP, form::SCOPE_KEY),
        write(ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL),
        write(ports::SCOPE_FORGET, form::SCOPE_KEY),
        read(ports::SCOPE_LOOK_UP, form::SCOPE_KEY, form::SCOPE_STATE),
        read(
            ports::SCOPE_OUTPUT,
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        ),
    ];
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
    let body = ScopeBody {
        declared: d.clone(),
        scope: Arc::clone(scope),
    };
    (d, body)
}

impl CompiledBody for ScopeBody {
    fn pin(&self) -> Pin {
        self.declared.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut verbs = self.declared.verbs.iter();
        let verb = verbs.find(|verb| verb.name == *name).unwrap();
        let args = core_pack_api::read_input(verb, &cx.place, input)?.args;
        let key = || postcard::from_bytes::<ScopeKey>(&args).unwrap().key;
        let mut scope = self.scope.lock().unwrap();
        let output = match last(name) {
            "describe" => enc(&scope.facts()),
            "launch" => {
                let launch: ScopeLaunch = postcard::from_bytes(&args).unwrap();
                scope.running.push(launch.key);
                let state = scope.state(launch.key);
                scope.launches.push(launch);
                enc(&state)
            }
            "output" => Vec::new(),
            "forget" => {
                let key = key();
                scope.ended.retain(|ended| *ended != key);
                enc(&scope.state(key))
            }
            _ => enc(&scope.state(key())),
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---- A vault that places, and the paired machine that serves ----

struct Rig {
    home: Vault,
    node: Vault,
    machine: Id,
    scope: Arc<Mutex<Scope>>,
    seq: u64,
}

impl Rig {
    fn open(disk_free_mib: u64) -> Rig {
        let scope = Arc::default();
        let (filler, filler_body) = scope_pack(&scope);
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(filler.clone(), filler_body);
        let mut home = Vault::open(build);
        home.install(&declaration());
        home.install(&filler);
        home.never_ask_for_reversible_work();
        let every = |period_ms| {
            let first = None;
            Trigger::Every { period_ms, first }.to_value()
        };
        for (key, value) in [
            // A test runs both loops itself.
            (keys::LOOP_PLACE_EVERY, every(3_600_000)),
            (keys::LOOP_SERVE_EVERY, every(3_600_000)),
            (fleet::EVERY, every(1_000)),
            (fleet::DEFAULT_RESERVE_MIB, Value::Int(100)),
            (keys::SCOPE_FILLED_BY, Value::Text(SCOPE.to_string())),
            (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
        ] {
            let change = home.set(None, key, value);
            home.done_or_confirmed(change, &Name::new("setting.set"));
        }
        let mut node = home.pair_a_second_machine();
        let holder = node.this_machine();
        home.give(holder, None, &[REPORT, jobs::LOOP_SERVE], Reach::Vault);
        home.give_a_full_copy(&mut node);
        let machine = holder.id;
        let mut rig = Rig {
            home,
            node,
            machine,
            scope,
            seq: 0,
        };
        rig.scope().machine = Some(machine);
        rig.scope().disk_free_mib = disk_free_mib;
        rig.serve();
        rig
    }

    fn scope(&self) -> MutexGuard<'_, Scope> {
        self.scope.lock().unwrap()
    }

    fn sync(&mut self) {
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    /// The machine measures itself, and its report is published at home.
    fn measure(&mut self, probes: Vec<Probe>) -> Snapshot {
        self.seq += 1;
        let all = |total| {
            let (free, leased, ceiling) = (total, 0, total);
            Some(Capacity {
                total,
                free,
                leased,
                ceiling,
            })
        };
        let running = self
            .scope()
            .running
            .iter()
            .map(|key| (*key, None))
            .collect();
        let sample = Sample {
            stamp: Stamp {
                machine: self.machine,
                membership: 1,
                boot: 1,
                seq: self.seq,
                at: Moment(self.node.now()),
            },
            load: Load {
                threads: all(16),
                ram: all(64_000),
                unheld_mib: Some(0),
                load_milli: Some(0),
                pressure: Some(0),
                cards: Vec::new(),
                running,
                strengths: Vec::new(),
            },
            probes,
        };
        done(
            self.node.as_this_machine(REPORT, &sample, world("a")),
            &REPORT,
        );
        self.sync();
        let observed = self.home.tick_after(1_500);
        assert!(observed.refused.is_empty(), "{:?}", observed.refused);
        self.sync();
        let page = (self.machine, 0_u32, 10_u32);
        let head: Option<Snapshot> = self.home.owner(INVENTORY, &page, world("a"));
        let head = head.expect("the report was published");
        assert_eq!(head.stamp, sample.stamp);
        head
    }

    /// An order of `mib` on the disks its pin names, in their order; naming none, on the scalar.
    fn order(&mut self, mib: u64, disks: &[Name]) -> Id {
        let pin = pin(mib, disks);
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &pin, world("a"));
        let args = PlaceArgs {
            workload,
            request: None,
            cutoff_ms: None,
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: None,
        };
        let placed: OrderOutcome = self.home.owner(verbs::ORDER_PLACE, &args, world("a"));
        placed.order
    }

    /// One pass of the placing loop: the orders it placed, each with the number of its attempt.
    fn place(&mut self) -> Vec<(Id, u16)> {
        let pass = self.home.owner_answer(jobs::LOOP_PLACE, &(), world("a"));
        let report: PassReport = decode(&done(pass, &jobs::LOOP_PLACE).0);
        self.sync();
        let placed = report.placed.into_iter();
        placed.map(|(order, n, _)| (order, n)).collect()
    }

    /// One pass of the machine's serving loop.
    fn serve(&mut self) {
        let pass = self.node.as_this_machine(jobs::LOOP_SERVE, &(), world("a"));
        done(pass, &jobs::LOOP_SERVE);
        self.sync();
    }

    fn seen(&mut self, order: Id) -> OrderSeen {
        let order = OrderRef { order };
        self.home.owner(verbs::ORDER_READ, &order, world("a"))
    }

    fn key_of(&mut self, order: Id, n: u16) -> Id {
        let placements = self.seen(order).placements;
        let of_n = |(number, _): &&(u16, _)| *number == n;
        placements.iter().find(of_n).unwrap().1.key
    }

    fn waits_for(&mut self, order: Id) -> Vec<Name> {
        match self.seen(order).state.state {
            OrderState::Open { blocked, .. } => blocked.into_iter().map(|b| b.word).collect(),
            other => panic!("the order does not wait: {other:?}"),
        }
    }

    /// The ledger as it is stored: every lease, with the volume its row is of.
    fn leases(&mut self) -> Vec<(Id, disk::Placed)> {
        let rows = self.home.stored_rows();
        self.home.reopen();
        let ledger = rows.into_iter().filter(|(key, _)| key.table == disk::LEASE);
        let of_volume = ledger.flat_map(|(key, row)| {
            let volume = Id::from_stored(&key.key[key.key.len() - 33..]).unwrap();
            let Leases { leases } = row.read_in_form().unwrap();
            leases.into_iter().map(move |placed| (volume, placed))
        });
        of_volume.collect()
    }

    fn ask(&self, mib: u64, places: &[Spot], booking: bool) -> Ask {
        Ask {
            machine: self.machine,
            bytes: mib * MIB,
            places: places.to_vec(),
            booking,
        }
    }

    /// Both reads: `gpu.storage.check` answers the plan of `gpu.storage.fit` when it fits, and refuses otherwise.
    fn fit(&mut self, ask: &Ask) -> Plan {
        let plan: Plan = self.home.owner(disk::FIT, ask, world("a"));
        let check = self.home.owner_answer(disk::CHECK, ask, world("a"));
        match plan.verdict().word() {
            None => assert_eq!(decode::<Plan>(&done(check, &disk::CHECK).0), plan),
            Some(word) => assert_eq!(refused(check).word, word),
        }
        plan
    }
}

fn pin(mib: u64, disks: &[Name]) -> WorkloadPin {
    WorkloadPin {
        spec: Vec::new(),
        scope_form: SCOPE_FORM,
        args: Vec::new(),
        request: Request {
            disk_mib: mib,
            ..Request::default()
        },
        network: NETWORK_NONE,
        require: disks.to_vec(),
        outputs: Vec::new(),
        retry_safe: true,
        resumable: false,
    }
}

const ON_FAST: Name = Name::new("gpu.require.disk.fast");

/// The assessment of an order of `mib` on `disks`, by a machine whose scalar is `scalar`.
fn assess(map: Option<&Snapshot>, machine: Id, scalar: u64, mib: u64, disks: &[Name]) -> Vec<Name> {
    let pin = pin(mib, disks);
    let order = OrderRow {
        workload: id("workload"),
        request: pin.request.clone(),
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
        network: NETWORK_NONE,
        placed_at: Moment(0),
    };
    let scope = Scope {
        machine: Some(machine),
        disk_free_mib: scalar,
        ..Scope::default()
    };
    let offer = OfferRow {
        facts: scope.facts(),
        execution: Name::new("on"),
        network: Vec::new(),
        roles: Vec::new(),
        accepts: Name::new("any"),
        keep_free: KeepFree::default(),
        drain_cleared_at: None,
        rented: None,
        seen_at: Moment(0),
    };
    let blocked = fleet::assess(map, &pin, &order, machine, &offer, Moment(0), 50);
    blocked.into_iter().map(|blocker| blocker.word).collect()
}

fn places(plan: &Plan) -> Vec<Option<Id>> {
    plan.candidates.iter().map(|c| c.place).collect()
}

#[test]
fn storage_fits_in_order() {
    let mut rig = Rig::open(400);
    let machine = rig.machine;

    // The machine offers its scalar and no sample: enough for a request that names no disk, and for no other.
    let unmeasured = rig.fit(&rig.ask(1, &[], false));
    let silent = Verdict::NoAnswer(Why::NoSample);
    assert_eq!((unmeasured.verdict(), unmeasured.first()), (silent, None));
    let (scalar, named) = (rig.order(10, &[]), rig.order(10, &[disk::BOUND]));
    assert_eq!(rig.place(), [(scalar, 1)]);
    assert_eq!(rig.waits_for(named), [words::DISK_UNKNOWN]);
    assert!(assess(None, machine, 10, 10, &[]).is_empty());
    let unknown = assess(None, machine, 10, 10, &[disk::BOUND]);
    assert_eq!(unknown, [words::DISK_UNKNOWN]);

    // Fast, scratch, then cold, whatever order they are mapped in; another lane's place is none of them.
    let mut foreign = probe("foreign", FAST, "x", 1_000);
    foreign.mount.lane = world("b");
    let mapped = |scratch: u64| {
        vec![
            probe("cold", COLD, "c", 900),
            foreign.clone(),
            probe("scratch", SCRATCH, "s", scratch),
            probe("fast", FAST, "f", 160),
        ]
    };
    let mut map = rig.measure(mapped(400));
    let in_order = ["fast", "scratch", "cold"].map(|name| Some(id(name)));
    // The scalar request above went to the scratch, which has 300 above its reserve.
    for (mib, name) in [
        (60, "fast"),
        (61, "scratch"),
        (290, "scratch"),
        (291, "cold"),
    ] {
        let plan = rig.fit(&rig.ask(mib, &[], false));
        assert_eq!(places(&plan), in_order);
        assert_eq!(plan.first().unwrap().place, Some(id(name)), "{mib} MiB");
        assert_eq!(plan.generation, Some(Generation::of(&map.stamp)));
    }
    let full = rig.fit(&rig.ask(801, &[], false));
    let rooms = [60, 290, 800].map(|mib| Some(mib * MIB));
    assert!(full.candidates.iter().map(|c| c.room).eq(rooms));
    assert_eq!((full.verdict(), full.first), (Verdict::NoRoom, None));
    let listed = [Spot::Place(id("cold")), Spot::Role(FAST)];
    let plan = rig.fit(&rig.ask(60, &listed, false));
    assert_eq!(places(&plan), [Some(id("cold")), Some(id("fast"))]);
    assert_eq!(plan.first, Some(0));

    // A caller with no lane there is told what a machine without a sample tells.
    let ask = rig.ask(1, &[], false);
    let elsewhere: Plan = rig.home.owner(disk::FIT, &ask, world("c"));
    assert_eq!(elsewhere.verdict(), silent);

    // A job's default is the scratch; on another disk the scratch must still hold its own reserve.
    let job = rig.fit(&rig.ask(291, &[], true));
    assert_eq!(places(&job), [Some(id("scratch"))]);
    assert_eq!(job.verdict(), Verdict::NoRoom);
    let on_fast = rig.ask(60, &[Spot::Role(FAST)], true);
    assert_eq!(rig.fit(&on_fast).first, Some(0));
    // Alone, the assessment takes every place it is shown for the order's: the inventory of the lane shows its own.
    let own = |disk: &Disk| disk.mount.lane == world("a");
    map.places.retain(own);
    assert!(assess(Some(&map), machine, 0, 60, &[ON_FAST]).is_empty());
    assert!(assess(Some(&map), machine, 0, 300, &[disk::BOUND]).is_empty());
    let short = [words::DISK_SHORT];
    assert_eq!(assess(Some(&map), machine, 900, 61, &[ON_FAST]), short);
    assert_eq!(assess(Some(&map), machine, 0, 1, &[]), short, "the scalar");
    let low = rig.measure(mapped(109));
    let vetoed = rig.fit(&on_fast);
    assert_eq!(vetoed.candidates[0].verdict, Verdict::Fits);
    assert_eq!(
        (vetoed.first, vetoed.scratch),
        (None, Some(Verdict::NoRoom))
    );
    assert_eq!(
        rig.fit(&rig.ask(60, &[Spot::Role(FAST)], false)).first,
        Some(0)
    );
    let mut below = low.clone();
    below.places.retain(own);
    let scratch = below.places.iter_mut().find(|d| d.mount.role == SCRATCH);
    scratch.unwrap().reserve = 110;
    assert_eq!(assess(Some(&below), machine, 900, 1, &[ON_FAST]), short);
    assert!(assess(Some(&below), machine, 900, 900, &[]).is_empty());

    // A disk that does not answer is not a full one, and an old sample answers for none.
    let mut late = mapped(400);
    late[0].elapsed_ms = 60_000;
    rig.measure(late);
    let unsure = rig.fit(&rig.ask(500, &[], false));
    let verdicts = unsure.candidates.iter().map(|c| c.verdict);
    let not_measured = Verdict::NoAnswer(Why::NotMeasured);
    assert!(verdicts.eq([Verdict::NoRoom, Verdict::NoRoom, not_measured]));
    assert_eq!(unsure.verdict(), not_measured);
    rig.home.machine.later(60_000);
    let old = rig.fit(&rig.ask(1, &[], false));
    assert_eq!(old.verdict(), Verdict::NoAnswer(Why::Stale));
}

#[test]
fn same_volume_leases() {
    // Two places lie on one volume, which has 400 MiB above its reserve; the scalar of its scratch says the same.
    let mapped = || {
        vec![
            probe("fast", FAST, "v", 500),
            probe("scratch", SCRATCH, "v", 500),
        ]
    };
    let mut rig = Rig::open(400);
    let map = rig.measure(mapped());
    let first = rig.order(300, &[ON_FAST]);
    let second = rig.order(300, &[disk::BOUND]);
    let scalar = rig.order(200, &[]);
    let third = rig.order(100, &[ON_FAST]);
    assert_eq!(rig.place(), [(first, 1), (third, 1)]);
    for waiting in [second, scalar] {
        assert_eq!(rig.waits_for(waiting), [words::DISK_SHORT]);
    }
    let (first_key, third_key) = (rig.key_of(first, 1), rig.key_of(third, 1));
    let leases = rig.leases();
    for ((volume, placed), (key, mib)) in leases.iter().zip([(first_key, 300), (third_key, 100)]) {
        let lease = &placed.lease;
        assert_eq!((lease.key, lease.bytes), (key, mib * MIB));
        assert_eq!((lease.place, lease.volume), (id("fast"), id("v")));
        assert_eq!((lease.machine, *volume), (rig.machine, lease.volume));
        assert_eq!(lease.generation, Generation::of(&map.stamp));
    }
    assert_eq!(leases.len(), 2);
    let scratch = [Spot::Place(id("scratch"))];
    assert_eq!(
        rig.fit(&rig.ask(1, &scratch, false)).verdict(),
        Verdict::NoRoom
    );
    assert!(rig.place().is_empty(), "the same bytes, one pass later");

    // The launch names the one place and the volume it was; the machine's journal holds that volume, and a rival
    // that comes by its other place finds what is left of it.
    rig.serve();
    let launches = rig.scope().launches.clone();
    assert_eq!(launches.len(), 2);
    let launch = launches.iter().find(|launch| launch.key == first_key);
    let launch = launch.unwrap();
    let on = Selection::of(&launch.require).expect("a launch on a named disk selects it");
    assert_eq!((on.place, on.volume), (id("fast"), id("v")));
    let (mut host, journal) = Host::of(rig.measure(mapped()));
    let job = host.request(launch.key, launch.request.disk_mib);
    let started = host.start_on(&journal, &job, &on).unwrap();
    let lease = started.volume.unwrap();
    assert_eq!(lease.lease, leases[0].1.lease);
    assert_eq!(lease.root, host.folder("fast", first_key));
    let by_scratch = Selection {
        place: id("scratch"),
        ..on
    };
    let rival = host.request(id("rival"), 101);
    let capacity = Err(Error::Capacity);
    assert_eq!(host.start_on(&journal, &rival, &by_scratch), capacity);
    host.unit = Unit::EmptyClean;
    let closed = host.status(&journal, first_key);
    assert_eq!((closed.state, closed.lease), (JobState::Closed, None));
    assert_eq!(closed.volume, Some(lease), "its folder is not empty yet");
    assert_eq!(host.start_on(&journal, &rival, &by_scratch), capacity);
    host.emptied = true;
    assert_eq!(host.status(&journal, first_key).volume, None);
    assert!(host.start_on(&journal, &rival, &by_scratch).is_ok());

    // At home the lease outlives its attempt, too: until the machine is seen without the key and without its folder.
    rig.scope().end(first_key);
    for _ in 0..3 {
        rig.serve();
    }
    assert!(rig.seen(first).attempts[0].1.end.is_some());
    assert!(rig.scope().ended.is_empty(), "the scope let the payload go");
    assert!(rig.place().is_empty(), "no sample since the end");
    let mut left = mapped();
    for place in &mut left {
        place.result.as_mut().unwrap().free = 200;
    }
    let folders = &mut left[0].result.as_mut().unwrap().folders;
    folders.push((first_key, 300));
    rig.measure(left);
    assert!(rig.place().is_empty(), "its folder is still there");
    assert_eq!(rig.leases().len(), 2);
    rig.measure(mapped());
    assert_eq!(rig.place(), [(second, 1)]);
    let second_key = rig.key_of(second, 1);
    let held: Vec<Id> = rig.leases().iter().map(|(_, l)| l.lease.key).collect();
    assert_eq!(held, [third_key, second_key]);
    assert_eq!(rig.waits_for(scalar), [words::DISK_SHORT]);
}

#[test]
fn a_retry_has_a_lease_of_its_own() {
    let mapped = |free| {
        vec![
            probe("fast", FAST, "v", free),
            probe("scratch", SCRATCH, "s", 100),
        ]
    };
    let mut rig = Rig::open(0);
    rig.measure(mapped(400));
    let order = rig.order(300, &[ON_FAST]);
    assert_eq!(rig.place(), [(order, 1)]);
    // The disk fills up before the machine serves the attempt: it judges the leased volume again, and asks nothing.
    rig.measure(mapped(399));
    rig.serve();
    let refused = rig.seen(order).attempts[0].1.clone();
    assert_eq!(refused.end.unwrap().cause, words::DISK_SHORT);
    assert!(refused.launch_not_asked && rig.scope().launches.is_empty());
    assert!(rig.place().is_empty());
    assert_eq!(rig.waits_for(order), [words::DISK_SHORT]);
    assert!(
        rig.leases().is_empty(),
        "nothing was written, nothing will be"
    );
    rig.measure(mapped(400));
    assert_eq!(rig.place(), [(order, 2)]);
    let (old, new) = (rig.key_of(order, 1), rig.key_of(order, 2));
    assert_ne!(old, new);
    // What proves that nothing is left of the first attempt frees nothing of the second.
    for _ in 0..2 {
        rig.measure(mapped(400));
        assert!(rig.place().is_empty());
        let held: Vec<Id> = rig.leases().iter().map(|(_, l)| l.lease.key).collect();
        assert_eq!(held, [new]);
        rig.serve();
    }
    let launched: Vec<Id> = rig.scope().launches.iter().map(|l| l.key).collect();
    assert_eq!(launched, [new]);
}

// ---- A host with its journal ----

const ENTRY: &[u8] = b"test entry bytes";

/// The map it measures at each probe is `map`; its manager starts no process.
struct Host {
    dir: TempDir,
    entry: NamedTempFile,
    keys: Keystore,
    signer: KeyHandle,
    facts: Facts,
    map: Result<Snapshot, Error>,
    mounts: PathBuf,
    emptied: bool,
    unit: Unit,
    created: RefCell<Vec<Record>>,
}

impl Host {
    /// Its scalar has no byte left.
    fn of(map: Snapshot) -> (Host, Journal) {
        let dir = tempfile::tempdir().unwrap();
        let entry = NamedTempFile::new().unwrap();
        fs::write(entry.path(), ENTRY).unwrap();
        let mut keys = Keystore::in_memory();
        let signer = keys.generate();
        let public = keys.public(&signer).unwrap();
        let machine = MachineId(map.stamp.machine);
        let journal = Journal::init(dir.path(), machine).unwrap();
        let facts = Facts {
            now: Moment(100),
            issuer: MachineId::of_key(&public),
            signer: public,
            generation: 3,
            starter: id("starter"),
            machine,
            enabled: true,
            paused: false,
            draining: false,
            available: true,
            free_threads: 8,
            free_bytes: 2048,
            free_disk: 0,
            free_devices: Vec::new(),
        };
        let host = Host {
            dir,
            entry,
            keys,
            signer,
            facts,
            map: Ok(map),
            mounts: PathBuf::from("/disks"),
            emptied: false,
            unit: Unit::Running,
            created: RefCell::default(),
        };
        (host, journal)
    }

    /// One that measures a fast disk and a scratch with 300 and 200 MiB above their reserves.
    fn measured() -> (Host, Journal) {
        let places = [("fast", FAST, 400), ("scratch", SCRATCH, 300)];
        let machine = id("machine");
        let stamp = Stamp {
            machine,
            membership: 1,
            boot: 1,
            seq: 1,
            at: Moment(100),
        };
        let load = Load {
            threads: None,
            ram: None,
            unheld_mib: None,
            load_milli: None,
            pressure: None,
            cards: Vec::new(),
            running: Vec::new(),
            strengths: Vec::new(),
        };
        let places = places.map(|(name, role, free)| {
            let Probe { mount, result, .. } = probe(name, role, name, free);
            Disk {
                mount,
                reserve: 100,
                at: stamp.at,
                age_ms: 0,
                state: fleet::snapshot::State::Known(result.unwrap(), false),
            }
        });
        Host::of(Snapshot {
            stamp,
            age_ms: 0,
            stale: false,
            load,
            places: places.to_vec(),
        })
    }

    fn map(&mut self) -> &mut Snapshot {
        self.map.as_mut().unwrap()
    }

    /// The measured figures of the place `name`.
    fn reading(&mut self, name: &str) -> &mut Reading {
        let places = &mut self.map().places;
        let disk = places.iter_mut().find(|disk| disk.mount.id == id(name));
        match &mut disk.unwrap().state {
            fleet::snapshot::State::Known(reading, _) => reading,
            other => panic!("{other:?}"),
        }
    }

    fn folder(&self, place: &str, key: Id) -> PathBuf {
        self.mounts.join(id(place).to_hex()).join(key.to_hex())
    }

    fn request(&self, key: Id, mib: u64) -> Job {
        Job {
            key,
            issuer: self.facts.issuer,
            generation: self.facts.generation,
            order: id("order"),
            attempt: 1,
            pin: ContentHash::of(ENTRY),
            starter: self.facts.starter,
            machine: self.facts.machine,
            resource: Resource::Cpu,
            threads: 1,
            memory_bytes: 1,
            disk_bytes: mib * MIB,
            entry: self.entry.path().to_owned(),
            args: Vec::new(),
            valid_from: Moment(100),
            expires: Moment(500),
            cutoff: Moment(400),
        }
    }

    fn start(&self, journal: &Journal, job: &Job) -> Result<Record, Error> {
        let signature = self.keys.sign(&self.signer, START, &enc(job)).unwrap();
        journal.start(job, &signature, self, self)
    }

    fn start_on(&self, journal: &Journal, job: &Job, on: &Selection) -> Result<Record, Error> {
        let signed = enc(&(job, on));
        let signature = self.keys.sign(&self.signer, START_ON_VOLUME, &signed);
        journal.start_on(job, on, &signature.unwrap(), self, self, self)
    }

    fn status(&self, journal: &Journal, key: Id) -> Record {
        journal.status_on(key, self, self).unwrap().unwrap()
    }

    fn saved(&self, key: Id) -> Option<Record> {
        committed(self.dir.path(), key).unwrap()
    }

    fn assert_locked(&self) {
        let contender = File::open(self.dir.path()).unwrap();
        let taken = contender.try_lock();
        assert!(matches!(taken, Err(TryLockError::WouldBlock)));
    }
}

impl Environment for Host {
    fn observe(&self, _key: Id) -> Result<Facts, Error> {
        self.assert_locked();
        Ok(self.facts.clone())
    }
}

impl Volumes for Host {
    fn probe(&self) -> Result<Snapshot, Error> {
        self.assert_locked();
        self.map.clone()
    }

    fn root(&self, place: Id) -> Result<PathBuf, Error> {
        self.assert_locked();
        Ok(self.mounts.join(place.to_hex()))
    }

    fn is_empty(&self, folder: &Path) -> Result<bool, Error> {
        self.assert_locked();
        assert!(folder.starts_with(&self.mounts));
        Ok(self.emptied)
    }
}

impl UnitManager for Host {
    fn create(&self, intent: &Record) -> Result<(), Error> {
        self.assert_locked();
        assert_eq!(intent.state, JobState::Intent);
        assert_eq!(self.saved(intent.key).as_ref(), Some(intent));
        self.created.borrow_mut().push(intent.clone());
        Ok(())
    }

    fn inspect(&self, _unit: &str) -> Result<Unit, Error> {
        self.assert_locked();
        Ok(self.unit)
    }

    fn stop(&self, _unit: &str) -> Result<(), Error> {
        Ok(())
    }
}

/// The place `name` of [`Host::measured`], which is a volume of the same name.
fn on(name: &str) -> Selection {
    Selection {
        place: id(name),
        volume: id(name),
    }
}

#[test]
fn the_journal_starts_nothing_on_a_volume_it_cannot_vouch_for() {
    type Change = fn(&mut Host);
    let refusals: [(Change, Error); 13] = [
        (|host| host.reading("fast").free -= 1, Error::Capacity),
        (|host| host.reading("scratch").free = 99, Error::Capacity),
        (|host| host.map().places[0].reserve += 1, Error::Capacity),
        (|host| host.reading("fast").total = 0, Error::NoAnswer),
        (|host| host.map().stale = true, Error::NoAnswer),
        (
            |host| host.map().stamp.machine = id("other"),
            Error::NoAnswer,
        ),
        (|host| host.map = Err(Error::NoAnswer), Error::NoAnswer),
        (|host| drop(host.map().places.remove(0)), Error::NoAnswer),
        (
            |host| host.map().places[0].mount.volume = id("other"),
            Error::Moved,
        ),
        (|host| host.facts.free_threads = 0, Error::Capacity),
        (|host| host.facts.free_bytes = 0, Error::Capacity),
        (|host| host.facts.paused = true, Error::Disabled),
        (|host| host.mounts = PathBuf::from("disks"), Error::Invalid),
    ];
    for (at, (change, error)) in refusals.into_iter().enumerate() {
        let (mut host, journal) = Host::measured();
        change(&mut host);
        let job = host.request(id("job"), 300);
        let refused = host.start_on(&journal, &job, &on("fast"));
        assert_eq!(refused, Err(error), "refusal {at}");
        assert_eq!(host.saved(job.key), None);
        assert!(host.created.borrow().is_empty());
    }
    // As it is measured it takes these bytes to the last one, though the host's scalar has none.
    let (host, journal) = Host::measured();
    let job = host.request(id("job"), 300);
    let of_another = host
        .keys
        .sign(&host.signer, START_ON_VOLUME, &enc(&(&job, on("scratch"))));
    let forged = journal.start_on(&job, &on("fast"), &of_another.unwrap(), &host, &host, &host);
    assert_eq!(
        forged,
        Err(Error::Authority),
        "the selection is signed, too"
    );
    let started = host.start_on(&journal, &job, &on("fast")).unwrap();
    assert_eq!(started.state, JobState::Running);
    let root = started.volume.as_ref().unwrap().root.clone();
    assert_eq!(root, host.folder("fast", job.key));
    assert_eq!(host.created.borrow()[0].volume, started.volume);
    // One device is one job's, on whichever disks they are.
    let (mut host, journal) = Host::measured();
    host.facts.free_devices = vec!["card".into()];
    let on_card = |key: &str| Job {
        resource: Resource::WholeDevice("card".into()),
        ..host.request(id(key), 1)
    };
    assert!(
        host.start_on(&journal, &on_card("one"), &on("fast"))
            .is_ok()
    );
    let other = host.start_on(&journal, &on_card("two"), &on("scratch"));
    assert_eq!(other, Err(Error::Capacity));
}

#[test]
fn a_restarted_host_addresses_the_map_of_now() {
    let (mut host, journal) = Host::measured();
    let job = host.request(id("job"), 300);
    let first = host.start_on(&journal, &job, &on("fast")).unwrap();
    let before = host.map().clone();
    drop(journal);

    // Another boot, and the same volume at another path: the lease is of the new map, and no second unit starts.
    host.map().stamp.boot = 2;
    host.mounts = PathBuf::from("/disks-after-the-boot");
    let journal = Journal::open(host.dir.path(), host.facts.machine).unwrap();
    assert_eq!(host.saved(job.key).as_ref(), Some(&first));
    let again = host.start_on(&journal, &job, &on("fast")).unwrap();
    let lease = again.volume.clone().unwrap();
    assert_eq!(lease.lease.generation, Generation::of(&host.map().stamp));
    assert_eq!(lease.root, host.folder("fast", job.key));
    assert_ne!(again.volume, first.volume);
    assert_eq!(host.saved(job.key).as_ref(), Some(&again));
    assert_eq!(host.status(&journal, job.key), again);
    assert_eq!(host.created.borrow().len(), 1);

    // A map from before the restart answers nothing any more, for this job or for a new one.
    let now = std::mem::replace(&mut host.map, Ok(before));
    let late = host.request(id("late"), 1);
    for refused in [
        host.start_on(&journal, &job, &on("fast")),
        host.start_on(&journal, &late, &on("scratch")),
        journal.status_on(job.key, &host, &host).map(Option::unwrap),
    ] {
        assert_eq!(refused, Err(Error::NoAnswer));
    }
    host.map = now;

    // The place came back as another disk. Whatever became of the unit, nothing is looked for there or freed.
    (host.unit, host.emptied) = (Unit::EmptyClean, true);
    host.map().places[0].mount.volume = id("another");
    let moved = journal.status_on(job.key, &host, &host);
    assert_eq!(moved, Err(Error::Moved));
    let closed = host.saved(job.key).unwrap();
    assert_eq!(
        (closed.state, closed.volume),
        (JobState::Closed, again.volume)
    );
    host.map().places[0].mount.volume = id("fast");
    assert_eq!(host.status(&journal, job.key).volume, None);
}

#[test]
fn a_key_stays_on_the_volume_it_started_on() {
    let (mut host, journal) = Host::measured();
    host.facts.free_disk = 1_000 * MIB;
    let (volume, scalar) = (host.request(id("job"), 10), host.request(id("scalar"), 10));
    host.start_on(&journal, &volume, &on("fast")).unwrap();
    let conflict = Err(Error::Conflict);
    assert_eq!(host.start_on(&journal, &volume, &on("scratch")), conflict);
    assert_eq!(host.start(&journal, &volume), conflict);
    let started = host.start(&journal, &scalar).unwrap();
    assert_eq!(started.volume, None);
    assert_eq!(host.start_on(&journal, &scalar, &on("fast")), conflict);
    assert_eq!(host.status(&journal, scalar.key), started);
    host.unit = Unit::EmptyClean;
    // The unit alone tells nothing of the volume: `status` closes the job, and the lease stands.
    let closed = journal.status(volume.key, &host).unwrap().unwrap();
    assert_eq!(closed.state, JobState::Closed);
    assert!(closed.volume.is_some());
    let over = Err(Error::Closed);
    assert_eq!(host.start_on(&journal, &volume, &on("fast")), over);
    assert_eq!(host.start(&journal, &volume), over);
}

#[test]
fn one_scratch_bears_both_kinds_of_request() {
    #[derive(serde::Serialize)]
    struct OldImage {
        machine: MachineId,
        jobs: BTreeMap<Id, (Job, JobState)>,
    }
    let (mut host, journal) = Host::measured();
    host.facts.free_disk = 200 * MIB;
    let scalar = host.request(id("scalar"), 120);
    host.start(&journal, &scalar).unwrap();
    // A journal that holds no volume is written as it always was.
    let image = fs::read(host.dir.path().join("jobs")).unwrap();
    let old = OldImage {
        machine: host.facts.machine,
        jobs: [(scalar.key, (scalar.clone(), JobState::Running))].into(),
    };
    assert_eq!(image[32..], enc(&old));

    // The scratch has 200 MiB above its reserve, of which the scalar request was promised 120.
    let (more, exact) = (host.request(id("more"), 81), host.request(id("exact"), 80));
    let capacity = Err(Error::Capacity);
    assert_eq!(host.start_on(&journal, &more, &on("scratch")), capacity);
    host.start_on(&journal, &exact, &on("scratch")).unwrap();
    let last = host.request(id("last"), 1);
    assert_eq!(host.start(&journal, &last), capacity, "the scalar bears it");
    assert_eq!(host.start_on(&journal, &last, &on("scratch")), capacity);
    let scratch = host.start_on(&journal, &last, &on("fast"));
    assert!(scratch.is_ok(), "another volume, and the reserve is whole");

    // Once both are written the map shows them, and they are taken from it no second time.
    let written = vec![(scalar.key, 120), (exact.key, 80)];
    host.map().load.running = written.iter().map(|(key, _)| (*key, None)).collect();
    let reading = host.reading("scratch");
    (reading.free, reading.folders) = (100 + 50, written);
    let (more, exact) = (host.request(id("more"), 51), host.request(id("fits"), 50));
    assert_eq!(host.start_on(&journal, &more, &on("scratch")), capacity);
    assert!(host.start_on(&journal, &exact, &on("scratch")).is_ok());
}
