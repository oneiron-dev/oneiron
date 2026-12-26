//! A lane goes from a box only after its archive was proved, and never while work holds it. Every
//! file here is a synthetic one: this side sees names, lengths and digests, never a disk.
use core_gate::core_body::part_a::setting::SET as SETTING_SET;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::fleet::retire::*;
use pack_gpu_jobs::fleet::snapshot::{Capacity, Load, Mount, Probe, Reading, Sample, Stamp};
use pack_gpu_jobs::fleet::{self, HEAD, WRONG_MACHINE, disk};
use pack_gpu_jobs::forms::{
    CancelArgs, End, Limits, NETWORK_NONE, OrderClass, OrderOutcome, OrderRef, OrderSeen,
    OrderState, PlaceArgs, REQUIRE_DEFAULT, Request as Need, RunningHere, ScopeFacts, ScopeKey,
    ScopeLaunch, ScopeState, Wait, Wishes, WorkloadPin, WorkloadRef, names as form,
};
use pack_gpu_jobs::{body, declaration, jobs, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const DAY: u64 = 86_400_000;
const SCOPE: &str = "retire-scope";
const SCOPE_FORM: Name = Name::new("retire-scope.form");

fn id(name: &str) -> Id {
    Id::of(Purpose::new("gpu.test_retire"), &[name.as_bytes()])
}

fn lane(name: &str) -> Place {
    Place::whole_world(id(name))
}

/// What runs at the paired box, by key. A call that is no machine's own is the home machine's.
#[derive(Clone, Default)]
struct Scope(Arc<Mutex<BTreeMap<Id, ScopeState>>>, Arc<Mutex<Option<Id>>>);

struct ScopeBody(Declaration, Scope);

impl Scope {
    fn running(&self) -> Vec<Id> {
        let all = self.0.lock().unwrap();
        let runs = |s: &ScopeState| matches!(s, ScopeState::Running { .. });
        all.iter()
            .filter(|(_, s)| runs(s))
            .map(|(k, _)| *k)
            .collect()
    }

    fn pack(&self) -> (Declaration, ScopeBody) {
        let entry = |last: &str| Name::parse(&format!("{SCOPE}.{last}")).unwrap();
        let rows = entry("rows");
        let mut d = Declaration::new(Name::new(SCOPE), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: rows.clone(),
            guarded: false,
        }];
        let read = |last: &str, operation, asked, answered| {
            VerbDecl::read(entry(last), asked, answered).filling(ports::SCOPE, operation)
        };
        let write = |last: &str, operation, asked| {
            let (class, effects) = (classes::REVERSIBLE_WORK, std::slice::from_ref(&rows));
            let verb = VerbDecl::write(
                entry(last),
                asked,
                form::SCOPE_STATE,
                class,
                Undo::Unstated,
                effects,
            );
            verb.filling(ports::SCOPE, operation)
        };
        let (key, state) = (form::SCOPE_KEY, form::SCOPE_STATE);
        d.verbs = vec![
            read(
                "describe",
                ports::SCOPE_DESCRIBE,
                form::NOTHING,
                form::SCOPE_FACTS,
            ),
            read("look_up", ports::SCOPE_LOOK_UP, key.clone(), state),
            read(
                "output",
                ports::SCOPE_OUTPUT,
                form::SCOPE_OUTPUT_ASK,
                form::SCOPE_OUTPUT_BYTES,
            ),
            write("launch", ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH),
            write("signal", ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL),
            write("stop", ports::SCOPE_STOP, key.clone()),
            write("forget", ports::SCOPE_FORGET, key),
        ];
        d.ports_filled = vec![ports::SCOPE];
        d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
        (d.clone(), ScopeBody(d, self.clone()))
    }
}

impl CompiledBody for ScopeBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|v| &v.name == name).unwrap();
        let args = core_pack_api::read_input(verb, &cx.place, input)?.args;
        let bytes = |value: &ScopeState| postcard::to_allocvec(value).unwrap();
        let key = || postcard::from_bytes::<ScopeKey>(&args).unwrap().key;
        let mut all = self.1.0.lock().unwrap();
        let output = match name.as_str().rsplit('.').next().unwrap() {
            "describe" => {
                let running = all
                    .iter()
                    .filter(|(_, s)| matches!(s, ScopeState::Running { .. }))
                    .map(|(key, _)| RunningHere {
                        key: *key,
                        cutoff_at: None,
                    })
                    .collect();
                let home = self.1.1.lock().unwrap().unwrap_or(cx.actor.id);
                let itself = cx.actor.kind == HolderKind::Machine;
                let facts = ScopeFacts {
                    machine: if itself { cx.actor.id } else { home },
                    scopes: vec![SCOPE_FORM],
                    bounds: [
                        REQUIRE_DEFAULT,
                        scope_bounds::MINIMUM_CONTRACT,
                        &[disk::BOUND],
                    ]
                    .concat(),
                    tools: vec![],
                    warm: vec![],
                    devices: vec![],
                    threads_total: 16,
                    threads_free: 16,
                    memory_total_mib: 64_000,
                    memory_free_mib: 64_000,
                    disk_free_mib: 100_000,
                    running,
                    ended: vec![],
                    ready: true,
                    drained_since: None,
                };
                postcard::to_allocvec(&facts).unwrap()
            }
            "launch" => {
                let asked: ScopeLaunch = postcard::from_bytes(&args).unwrap();
                let state = ScopeState::Running { cutoff_at: None };
                all.insert(asked.key, state.clone());
                bytes(&state)
            }
            "stop" => {
                let end = End {
                    cause: words::STOPPED,
                    occupied_ms: 10,
                    exit: None,
                    checkpoint: None,
                };
                let outputs = vec![];
                let state = ScopeState::Ended { end, outputs };
                all.insert(key(), state.clone());
                bytes(&state)
            }
            "look_up" => bytes(all.get(&key()).unwrap_or(&ScopeState::NotKnown)),
            _ => bytes(&ScopeState::NotKnown),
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
        Ok(vec![])
    }
}

/// The home machine and one paired box, which maps a lane and an archive.
struct Rig {
    home: Vault,
    node: Vault,
    scope: Scope,
    seq: u64,
    boot: u64,
    booked: u64,
    /// The folders that work left on the lane's mount, by its key, with their size.
    left: Vec<(Id, u64)>,
    /// A mount that does not answer in time, and one that is under its reserve.
    silent: Option<Id>,
    full: Option<Id>,
    mounts: Vec<Mount>,
}

fn mount(name: &str, role: Name, volume: &str, lane: Place) -> Mount {
    Mount {
        id: id(name),
        role,
        volume: id(volume),
        lane,
        floor: 0,
        booked: 0,
        quota: None,
    }
}

impl Rig {
    fn open() -> Rig {
        let scope = Scope::default();
        let (filler, filler_body) = scope.pack();
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(filler.clone(), filler_body);
        let mut home = Vault::open(build);
        home.install(&declaration());
        home.install(&filler);
        home.never_ask_for_reversible_work();
        // The two loops run when a test says so.
        let hour = Trigger::Every {
            period_ms: 3_600_000,
            first: None,
        };
        for (key, value) in [
            (keys::LOOP_PLACE_EVERY, hour.to_value()),
            (keys::LOOP_SERVE_EVERY, hour.to_value()),
            (keys::SCOPE_FILLED_BY, Value::Text(SCOPE.into())),
            (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
            // Nobody's disk keeps room back by itself: the Owner says how much each one keeps.
            (fleet::DEFAULT_RESERVE_MIB, Value::Int(51_200)),
        ] {
            let change = home.set(None, key, value);
            home.done_or_confirmed(change, &SETTING_SET);
        }
        let mut node = home.pair_a_second_machine();
        *scope.1.lock().unwrap() = Some(home.this_machine().id);
        let powers = [fleet::REPORT, REPORT, WORK, jobs::LOOP_SERVE];
        home.give(node.this_machine(), None, &powers, Reach::Vault);
        home.give_a_full_copy(&mut node);
        let mounts = vec![
            mount("data", Name::new("data"), "disk", lane("a")),
            mount("other", Name::new("data"), "disk", lane("b")),
            mount("kept", ROLE_ARCHIVE, "vault", lane("a")),
        ];
        Rig {
            home,
            node,
            scope,
            seq: 0,
            boot: 1,
            booked: 0,
            left: vec![],
            silent: None,
            full: None,
            mounts,
        }
    }

    fn box_id(&mut self) -> Id {
        self.node.this_machine().id
    }

    fn sync(&mut self) {
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    /// What the mounts may be used for, as the Owner sets it.
    fn may(&mut self, all: &[(&str, &[&str])]) {
        let list = |what: &[&str]| what.iter().map(|w| Value::Text((*w).into())).collect();
        let entry = |(name, what): &(&str, &[&str])| (id(name).to_hex(), Value::List(list(what)));
        let map = Value::Map(all.iter().map(entry).collect());
        let change = self.home.set(None, MAY, map);
        self.home.done_or_confirmed(change, &SETTING_SET);
        self.sync();
    }

    fn sample(&mut self, machine: Id, at: u64) -> Sample {
        self.seq += 1;
        let reading = |free, folders| Reading {
            total: 200_000,
            free,
            used: 200_000 - free,
            folders,
        };
        let size = |total| Capacity {
            total,
            free: total,
            leased: 0,
            ceiling: total,
        };
        let mut mounts = self.mounts.clone();
        mounts[0].booked = self.booked;
        let (silent, full, own) = (self.silent, self.full, self.mounts[0].id);
        let probe = |mount: Mount| {
            let free = if full == Some(mount.id) { 9 } else { 150_000 };
            let folders = if own == mount.id {
                self.left.clone()
            } else {
                vec![]
            };
            Probe {
                elapsed_ms: if silent == Some(mount.id) { 9_000 } else { 1 },
                result: Some(reading(free, folders)),
                mount,
            }
        };
        Sample {
            stamp: Stamp {
                machine,
                membership: 1,
                boot: self.boot,
                seq: self.seq,
                at: Moment(at),
            },
            load: Load {
                threads: Some(size(16)),
                ram: Some(size(64_000)),
                unheld_mib: Some(0),
                load_milli: Some(0),
                pressure: Some(0),
                cards: vec![],
                running: vec![],
                strengths: vec![],
            },
            probes: mounts.into_iter().map(probe).collect(),
        }
    }

    /// The box says how it is, and the copies are exchanged.
    fn beat(&mut self) {
        let (machine, at) = (self.box_id(), self.node.now());
        let sample = self.sample(machine, at);
        let sent = self.node.as_this_machine(fleet::REPORT, &sample, lane("a"));
        done(sent, &fleet::REPORT);
        self.sync();
    }

    /// The home machine publishes what the box says, and the box offers itself: work may start
    /// there.
    fn opens(&mut self) {
        self.beat();
        self.home.tick_after(31_000);
        self.sync();
        self.serve();
    }

    /// One regular pass with a box that is up.
    fn regular(&mut self) {
        let mut passed = false;
        for _ in 0..2 {
            self.beat();
            let tick = self.home.tick_after(31_000);
            assert!(tick.refused.is_empty(), "{:?}", tick.refused);
            passed |= tick.receipts.iter().any(|r| r.verb == PASS);
        }
        assert!(passed, "the regular pass runs within a minute");
        self.beat();
    }

    fn retire(&mut self) -> Id {
        self.home.owner(RETIRE, &Ask::default(), lane("a"))
    }

    fn read(&mut self, request: Option<Id>, lane: Place) -> Vec<Standing> {
        let page = Page {
            request,
            offset: 0,
            limit: 100,
        };
        self.home.owner(READ, &page, lane)
    }

    fn standing(&mut self, request: Id) -> Standing {
        let mut seen = self.read(Some(request), lane("a"));
        seen.pop().expect("the request stands")
    }

    fn at(&mut self, request: Id, machine: Id) -> Step {
        let boxes = self.standing(request).boxes;
        let (_, progress) = boxes.into_iter().find(|(id, _)| *id == machine).unwrap();
        progress.expect("a pass looked at the box").step
    }

    fn step(&mut self, request: Id) -> Step {
        let machine = self.box_id();
        self.at(request, machine)
    }

    fn work(&mut self) -> Vec<Work> {
        let asked = self.node.as_this_machine(WORK, &(), lane("a"));
        decode(&done(asked, &WORK).0)
    }

    fn says(&mut self, request: Id, said: Said) {
        let word = self.word(request, said);
        let told = self.node.as_this_machine(REPORT, &word, lane("a"));
        done(told, &REPORT);
        self.sync();
    }

    fn word(&mut self, request: Id, said: Said) -> Word {
        Word {
            request,
            machine: self.box_id(),
            said,
            warm: None,
        }
    }

    /// The box reads its files and answers, truly unless the test changes the answer.
    fn proves(&mut self, request: Id, change: impl FnOnce(&mut Proof)) {
        let mut proof = proof_of(&self.ordered(), files(3));
        change(&mut proof);
        self.says(request, Said::Archived(proof));
        self.regular();
    }

    fn ordered(&mut self) -> Order {
        match self.work().pop() {
            Some(Work::Archive(order)) => order,
            other => panic!("the box is asked to copy: {other:?}"),
        }
    }

    fn permitted(&mut self) -> Permit {
        match self.work().pop() {
            Some(Work::Remove(permit)) => permit,
            other => panic!("the box may remove: {other:?}"),
        }
    }

    fn serve(&mut self) {
        let served = self.node.as_this_machine(jobs::LOOP_SERVE, &(), lane("a"));
        done(served, &jobs::LOOP_SERVE);
        self.sync();
    }

    fn place(&mut self) {
        let placed = self.home.owner_answer(jobs::LOOP_PLACE, &(), lane("a"));
        done(placed, &jobs::LOOP_PLACE);
        self.sync();
    }

    /// An order in the lane that only the paired box may run.
    fn order(&mut self, name: &str) -> Id {
        self.order_that_requires(name, vec![])
    }

    fn order_that_requires(&mut self, name: &str, require: Vec<Name>) -> Id {
        let pin = WorkloadPin {
            spec: name.as_bytes().to_vec(),
            scope_form: SCOPE_FORM,
            args: vec![],
            request: Need::default(),
            network: NETWORK_NONE,
            require,
            outputs: vec![],
            retry_safe: true,
            resumable: false,
        };
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &pin, lane("a"));
        let args = PlaceArgs {
            workload,
            request: None,
            cutoff_ms: None,
            limits: Limits {
                machines: vec![self.box_id()],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: None,
        };
        let placed: OrderOutcome = self.home.owner(verbs::ORDER_PLACE, &args, lane("a"));
        placed.order
    }

    fn state(&mut self, order: Id) -> OrderState {
        let order = OrderRef { order };
        let seen: OrderSeen = self.home.owner(verbs::ORDER_READ, &order, lane("a"));
        seen.state.state
    }

    /// The order waits because files are being removed at the box.
    fn waits_for_the_lane(&mut self, order: Id) -> bool {
        self.opens();
        for _ in 0..3 {
            self.place();
            self.serve();
        }
        let state = self.state(order);
        let OrderState::Open { blocked, .. } = &state else {
            panic!("the order waits: {state:?}");
        };
        let node = Some(self.box_id());
        let mut closed = blocked.iter().filter(|b| b.word == words::LANE_CLOSED);
        closed.any(|b| b.machine == node) && self.scope.running().is_empty()
    }

    fn cancel(&mut self, order: Id) {
        let args = CancelArgs {
            order,
            why: words::STOPPED,
            key: None,
        };
        let _: OrderOutcome = self.home.owner(verbs::ORDER_CANCEL, &args, lane("a"));
        self.sync();
        self.serve();
        self.serve();
    }
}

fn files(n: u8) -> FileSet {
    let file = |n: u8| ((id("data"), vec![b'f', n]), (1, BlobHash::of(&[n])));
    FileSet::of(&(0..n).map(file).collect())
}

fn proof_of(order: &Order, set: FileSet) -> Proof {
    let at = order.sources.iter().chain([&order.archive]);
    Proof {
        order: order.id(),
        generation: order.generation,
        volumes: at.map(|at| (at.mount, at.volume)).collect(),
        source: set,
        archive: set,
        newest: None,
    }
}

fn receipt_of(permit: &Permit, at: u64) -> Receipt {
    Receipt {
        permit: permit.id(),
        removed: *permit.files(),
        at: Moment(at),
    }
}

fn waits(step: &Step) -> Name {
    match step {
        Step::Pending { why, .. } => why.clone(),
        other => panic!("the box waits: {other:?}"),
    }
}

const ALL_MAY: &[(&str, &[&str])] = &[("data", &["read", "destroy"]), ("kept", &["archive"])];

#[test]
fn requested_retirement_verified() {
    let mut rig = Rig::open();
    let node = rig.box_id();
    // The home machine offers itself and never said what it maps. The other box did, and went down.
    let down = rig.home.this_machine().id;
    let served = rig.home.owner_answer(jobs::LOOP_SERVE, &(), lane("a"));
    done(served, &jobs::LOOP_SERVE);
    rig.beat();
    rig.home.tick_after(120_000);

    let nobody = Ask::default();
    let nobody = rig.home.owner_answer(RETIRE, &nobody, lane("nowhere"));
    assert_eq!(refused(nobody).word, why::NO_BOX);
    let boxes = vec![id("strange")];
    let strange = rig.home.owner_answer(RETIRE, &Ask { boxes }, lane("a"));
    assert_eq!(refused(strange).word, words::NO_SUCH_MACHINE);
    let boxes = vec![down, node];
    let request: Id = rig.home.owner(RETIRE, &Ask { boxes }, lane("a"));
    let made = rig.standing(request);
    assert_eq!(made.request.lane, lane("a"));
    let kept = made.request.until.0 - made.request.asked_at.0;
    assert_eq!(kept, 14 * DAY, "a request is kept for fourteen days");
    for target in &made.request.boxes {
        let own = [id("data")];
        let mapped = if target.machine == node {
            &own[..]
        } else {
            &[]
        };
        assert_eq!(target.mounts, mapped, "only the lane's own mount");
    }
    assert_eq!(made.request.boxes.len(), 2);
    // The targeted pass follows at the next tick; the regular one is not due yet.
    let tick = rig.home.tick_after(10);
    assert!(tick.receipts.iter().any(|r| r.verb == TARGETED));
    assert!(tick.receipts.iter().all(|r| r.verb != PASS));
    assert_eq!(waits(&rig.at(request, down)), why::BOX_DOWN);
    assert_eq!(waits(&rig.step(request)), why::BOX_DOWN);
    // One is up again. Nothing is allowed by default: a request opens nothing.
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::MAY_NOT_READ);
    assert_eq!(waits(&rig.at(request, down)), why::BOX_DOWN);

    // Each authority is given on its own, and one is never taken for another.
    rig.may(&[("data", &["read"]), ("kept", &["read", "destroy"])]);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::MAY_NOT_ARCHIVE);
    rig.may(&[("data", &["read"]), ("kept", &["archive"])]);

    // What is missing, silent or full is waited for. An archive of another lane is none for this
    // one.
    let kept = |rig: &mut Rig, wrong: fn(&mut Rig)| {
        let as_it_was = rig.mounts.clone();
        wrong(rig);
        rig.regular();
        (rig.mounts, rig.silent, rig.full) = (as_it_was, None, None);
        waits(&rig.step(request))
    };
    let missing = kept(&mut rig, |rig| drop(rig.mounts.remove(0)));
    assert_eq!(missing, why::MOUNT_MISSING);
    let silent = kept(&mut rig, |rig| rig.silent = Some(id("data")));
    assert_eq!(silent, why::MOUNT_UNKNOWN);
    let silent = kept(&mut rig, |rig| rig.silent = Some(id("kept")));
    assert_eq!(silent, why::MOUNT_UNKNOWN);
    let full = kept(&mut rig, |rig| rig.full = Some(id("kept")));
    assert_eq!(full, why::ARCHIVE_LOW);
    let elsewhere = kept(&mut rig, |rig| rig.mounts[2].lane = lane("b"));
    assert_eq!(elsewhere, why::NO_ARCHIVE);
    rig.regular();
    let order = rig.ordered();
    assert_eq!((order.request, order.machine), (request, node));
    assert_eq!(order.archive.mount, id("kept"));
    assert_eq!(order.sources.len(), 1);

    // Only the box speaks for the box, and only on the step that stands.
    let truth = Said::Archived(proof_of(&order, files(3)));
    let word = rig.word(request, truth.clone());
    let not_the_box = refused(rig.home.owner_answer(REPORT, &word, lane("a")));
    assert_eq!(not_the_box.word, WRONG_MACHINE);
    let old = rig.word(
        request,
        Said::Held {
            step: id("another step"),
            why: why::CHANGED,
        },
    );
    let old = refused(rig.node.as_this_machine(REPORT, &old, lane("a")));
    assert_eq!(old.word, why::OLD_WORD);

    // A proof that does not hold leads back to the start, never on.
    for (fault, expected) in [
        ("partial", why::PARTIAL),
        ("volume", why::CHANGED),
        ("boot", why::CHANGED),
    ] {
        rig.proves(request, |proof| match fault {
            "partial" => proof.archive = files(2),
            "volume" => proof.volumes[1].1 = id("another disk"),
            _ => proof.generation.boot += 1,
        });
        assert_eq!(waits(&rig.step(request)), expected, "{fault}");
        assert_eq!(rig.work(), vec![], "{fault}");
        // Each try the box gives up doubles its wait for the next one.
        rig.home.tick_after(240_000);
        rig.regular();
    }
    // A new boot voids the proof of the old one: the same files are proved again.
    let before = rig.ordered();
    rig.boot += 1;
    rig.beat();
    assert_eq!(rig.work(), vec![], "the box is not the one that was asked");
    rig.regular();
    let order = rig.ordered();
    assert_eq!(order.generation.boot, before.generation.boot + 1);

    // A proof that holds still removes nothing before the Owner lets the originals go.
    rig.proves(request, |_| {});
    assert_eq!(waits(&rig.step(request)), why::MAY_NOT_DESTROY);
    assert_eq!(rig.work(), vec![]);
    rig.may(ALL_MAY);
    rig.regular();
    let permit = rig.permitted();
    assert_eq!((permit.order(), permit.files()), (&order, &files(3)));

    // A permit ends only with the box's word on exactly these files.
    let mut wrong = receipt_of(&permit, rig.node.now());
    wrong.removed = files(2);
    rig.says(request, Said::Removed(wrong));
    rig.regular();
    assert_eq!(rig.step(request), Step::Remove(permit.clone()));
    let receipt = receipt_of(&permit, rig.node.now());
    rig.says(request, Said::Removed(receipt.clone()));
    rig.regular();
    let Step::Retired(retired) = rig.step(request) else {
        panic!("the box is retired: {:?}", rig.step(request));
    };
    assert_eq!((retired.permit(), retired.receipt()), (&permit, &receipt));
    assert_eq!(rig.work(), vec![]);

    // The other box is still down. Its time ends without a success, and nothing is taken back.
    assert_eq!(waits(&rig.at(request, down)), why::BOX_DOWN);
    rig.home.tick_after(14 * DAY);
    rig.home.tick_after(61_000);
    assert_eq!(rig.at(request, down), Step::Lapsed(why::BOX_DOWN));
    let whole = rig.standing(request);
    assert_eq!(whole.request, made.request, "word for word");
    rig.home.reopen();
    assert_eq!(rig.standing(request), whole, "after a restart");
    let elsewhere = rig.read(Some(request), lane("b"));
    assert_eq!(elsewhere, vec![], "a lane is read where it lies");
    // No machine went with the lane: its box and its last snapshot stand.
    let heads = rig.home.stored_rows();
    let heads = heads.iter().filter(|(key, _)| key.table == HEAD).count();
    assert_eq!(heads, 1);
}

#[test]
fn leased_work_stays() {
    let mut rig = Rig::open();
    rig.may(ALL_MAY);
    rig.opens();
    let order = rig.order("held");
    rig.place();
    // The order is on its way to the box: that is a lease already.
    let request = rig.retire();
    rig.home.tick_after(10);
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    rig.serve();
    assert_eq!(rig.scope.running().len(), 1, "{:?}", rig.state(order));
    let unasked: &[&str] = &["read", "destroy", "regular"];
    rig.may(&[("data", unasked), ("kept", &["archive"])]);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    assert_eq!(rig.work(), vec![]);
    let taken = rig.read(None, lane("a"));
    let taken: Vec<_> = taken.iter().map(|standing| standing.id).collect();
    assert_eq!(taken, [request], "the regular pass takes no leased lane");

    // The lease ends, and the files are proved.
    rig.may(ALL_MAY);
    rig.cancel(order);
    assert_eq!(rig.scope.running(), vec![]);
    rig.regular();
    let first = rig.ordered();
    // A booking on the mount is a lease too, and it voids what was allowed at once.
    rig.booked = 5;
    rig.beat();
    assert_eq!(rig.work(), vec![]);
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    rig.booked = 0;
    rig.regular();
    assert_eq!(rig.ordered(), first, "the same facts give the same order");
    rig.proves(request, |_| {});
    let permit = rig.permitted();

    // While the permit stands no order starts in the lane at this box.
    let late = rig.order("late");
    assert!(rig.waits_for_the_lane(late));

    // Something starts at the box that no row knows: the permit is not given any more.
    let stray = ScopeState::Running { cutoff_at: None };
    rig.scope.0.lock().unwrap().insert(id("stray"), stray);
    rig.serve();
    assert_eq!(rig.work(), vec![Work::Stop(permit.clone())]);
    let step = permit.id();
    let why = why::WITHDRAWN;
    rig.says(request, Said::Held { step, why });
    rig.scope.0.lock().unwrap().remove(&id("stray"));
    rig.serve();
    rig.regular();
    assert_eq!(waits(&rig.step(request)), why::WITHDRAWN);

    // With the permit gone the work that waited starts, and it holds the lane again.
    rig.opens();
    rig.place();
    rig.serve();
    assert_eq!(rig.scope.running().len(), 1);
    for _ in 0..4 {
        rig.regular();
    }
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    assert_eq!(rig.work(), vec![]);
}

/// Work that ended can leave files behind. The disk it was promised stays promised until the box
/// finds nothing of it there any more, and the lane waits as long.
#[test]
fn a_lane_waits_for_what_ended_work_left_on_its_disk() {
    let mut rig = Rig::open();
    let scratch = mount("scratch", disk::SCRATCH, "disk", lane("a"));
    rig.mounts.push(scratch);
    let originals: &[&str] = &["read", "destroy"];
    let archive: &[&str] = &["archive"];
    rig.may(&[
        ("data", originals),
        ("scratch", originals),
        ("kept", archive),
    ]);
    rig.opens();
    let on_the_lane = Name::parse(&format!("{}.data", disk::BOUND)).unwrap();
    let order = rig.order_that_requires("writes", vec![on_the_lane]);
    rig.place();
    rig.serve();
    let running = rig.scope.running();
    let [key] = running[..] else {
        panic!("it runs: {:?}", rig.state(order));
    };
    let request = rig.retire();
    rig.cancel(order);
    assert_eq!(rig.scope.running(), vec![]);
    // The attempt has its end, the scope knows nothing of it, and the placing loop looks again.
    rig.left = vec![(key, 5)];
    for _ in 0..2 {
        rig.regular();
        rig.serve();
        rig.place();
    }
    assert_eq!(waits(&rig.step(request)), why::LEASED);
    assert_eq!(rig.work(), vec![]);
    rig.left = vec![];
    for _ in 0..2 {
        rig.regular();
        rig.serve();
        rig.place();
    }
    let sources: Vec<Id> = rig.ordered().sources.iter().map(|s| s.mount).collect();
    assert_eq!(sources, [id("data"), id("scratch")]);
}

#[test]
fn a_regular_pass_takes_idle_lanes_and_cold_logs_where_it_may() {
    let mut rig = Rig::open();
    rig.home.tick_after(30 * DAY);
    let shelf = mount("kept-b", ROLE_ARCHIVE, "vault", lane("b"));
    let logs = mount("logs", ROLE_LOGS, "disk", lane("b"));
    rig.mounts.extend([shelf, logs]);
    let all = |extra: &'static [&'static str]| {
        let archives: [(&str, &[&str]); 2] = [("kept", &["archive"]), ("kept-b", &["archive"])];
        [("data", extra), ("logs", extra)]
            .into_iter()
            .chain(archives)
            .collect::<Vec<_>>()
    };
    let seen = |rig: &mut Rig| {
        let mut all = rig.read(None, lane("a"));
        all.extend(rig.read(None, lane("b")));
        all
    };
    // Every other authority together does not let it take a mount unasked.
    rig.may(&all(&["read", "destroy"]));
    rig.serve();
    rig.regular();
    assert_eq!(seen(&mut rig), vec![]);

    // A box that runs no work is left alone, unless its mounts say otherwise.
    let paused = Value::Name(Name::new("paused"));
    let change = rig.home.set(None, keys::MACHINE_EXECUTION, paused);
    rig.home.done_or_confirmed(change, &SETTING_SET);
    rig.may(&all(&["read", "regular"]));
    rig.serve();
    rig.regular();
    assert_eq!(seen(&mut rig), vec![]);
    rig.may(&all(&["read", "regular", "disabled"]));
    rig.regular();
    let made = seen(&mut rig);
    let [data, logs] = &made[..] else {
        panic!("one request for each mount: {made:?}");
    };
    for (standing, mount) in [(data, "data"), (logs, "logs")] {
        assert_eq!(standing.request.boxes.len(), 1);
        assert_eq!(standing.request.boxes[0].mounts, [id(mount)]);
    }
    let cold = |standing: &Standing| Moment(standing.request.asked_at.0 - 7 * DAY);
    assert_eq!(
        data.request.files,
        Files::AllUnchangedSince(cold(data)),
        "a lane goes whole, when nothing of it changed for seven days"
    );
    assert_eq!(logs.request.files, Files::UnchangedSince(cold(logs)));
    rig.regular();
    assert_eq!(seen(&mut rig).len(), 2, "one request at a time");

    // The lane was used after all: that request ends, and the next waits until it can be cold.
    let warm = Moment(rig.node.now() - DAY);
    let (request, mut step) = (data.id, None);
    for work in rig.work() {
        if let Work::Archive(order) = work
            && order.request == request
        {
            step = Some(order.id());
        }
    }
    let (step, why) = (step.expect("the lane is to be copied"), why::WARM);
    let mut word = rig.word(request, Said::Held { step, why });
    word.warm = Some(warm);
    let told = rig.node.as_this_machine(REPORT, &word, lane("a"));
    done(told, &REPORT);
    rig.sync();
    rig.regular();
    assert_eq!(rig.step(request), Step::Lapsed(why::WARM));
    rig.home.tick_after(5 * DAY);
    rig.regular();
    assert_eq!(rig.read(None, lane("a")).len(), 1);
    rig.home.tick_after(DAY);
    rig.regular();
    assert_eq!(rig.read(None, lane("a")).len(), 2);
}

#[test]
fn a_request_made_at_another_machine_is_taken_at_home() {
    let mut rig = Rig::open();
    let node = rig.node.this_machine();
    rig.home.give(node, None, &[RETIRE], Reach::Vault);
    rig.may(ALL_MAY);
    rig.beat();
    rig.home.tick_after(31_000);
    rig.sync();
    let made = rig.node.as_this_machine(RETIRE, &Ask::default(), lane("a"));
    let request: Id = decode(&done(made, &RETIRE).0);
    // Only the home machine moves a retirement on: the pass that is due here is dropped, not run.
    rig.home.tick_after(61_000);
    let (_, refused) = rig.node.ticks_and_refusals(1);
    let stored = rig.node.stored_rows();
    assert!(stored.iter().all(|(key, _)| key.table != PROGRESS));
    rig.node.reopen();
    let [dropped] = &refused[..] else {
        panic!("one pass is dropped: {refused:?}");
    };
    assert_eq!(dropped.word, Name::new("schedule.past_its_window"));
    assert!(dropped.why.contains(TARGETED.as_str()), "{dropped:?}");
    rig.regular();
    assert_eq!(rig.ordered().request, request);
    assert_eq!(rig.standing(request).request.by, node);
}

#[test]
fn a_lane_stays_closed_until_the_box_says_how_its_permit_ended() {
    let mut rig = Rig::open();
    rig.may(ALL_MAY);
    rig.beat();
    let request = rig.retire();
    rig.regular();
    rig.proves(request, |_| {});
    let permit = rig.permitted();
    // The time of the request ends while the box is silent. It may have moved files aside.
    rig.home.tick_after(14 * DAY);
    rig.regular();
    assert_eq!(rig.step(request), Step::Remove(permit.clone()));
    assert_eq!(rig.work(), [Work::Stop(permit.clone())]);
    rig.opens();
    let late = rig.order("late");
    assert!(rig.waits_for_the_lane(late));
    // A receipt from after that time is no success.
    let too_late = receipt_of(&permit, rig.node.now());
    rig.says(request, Said::Removed(too_late));
    rig.regular();
    assert_eq!(rig.step(request), Step::Remove(permit.clone()));

    let (step, why) = (permit.id(), why::WITHDRAWN);
    rig.says(request, Said::Held { step, why });
    rig.regular();
    assert_eq!(rig.step(request), Step::Lapsed(why::WITHDRAWN));
    rig.opens();
    rig.place();
    rig.serve();
    assert_eq!(rig.scope.running().len(), 1, "the lane is open again");
}
