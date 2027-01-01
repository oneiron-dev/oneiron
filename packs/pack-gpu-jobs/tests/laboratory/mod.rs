//! A vault, paired hosts, and a row store for cases that need to replay a racing write.
#![allow(dead_code)]

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{KeyDecl, SettingPlace, Value};
use core_pack_api::gate_facts::{self, HomeIdentityAnswer, HomeIdentityRequest};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Change, Draft, Op, Row, RowKey, Stamp as RowStamp, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, Declaration, InnerCall,
    PortAnswer, PortCall, SettingOrigin, SigningAct, Version,
};
use core_store::{Store, WriteHandle};
use pack_gpu_jobs::fleet::admission::{
    AdmissionRecord, EffectiveMarks, Generation, MarkOrigins, PolicyObservation, VerifiedMark,
};
use pack_gpu_jobs::fleet::boxes::{COOLDOWN, Cooldown, Refused};
use pack_gpu_jobs::fleet::cache::{self, Root, Stage, Tree};
use pack_gpu_jobs::fleet::disk::{BOUND, SCRATCH};
use pack_gpu_jobs::fleet::history::{
    HISTORY, HistoryAsk, HistoryOf, HistoryPage, HistoryWhat, NOTE, RunSeen,
};
use pack_gpu_jobs::fleet::measured::{Reported, Sampled};
use pack_gpu_jobs::fleet::snapshot::{
    Capacity, Disk, Load, Mount, Reading, Sample, Snapshot, Stamp, State,
};
use pack_gpu_jobs::fleet::{self, ADMISSION, HEAD, REPORT};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{PACK, body, declaration, jobs, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::LazyLock;

mod scope;
pub use scope::*;
pub mod rent;

pub fn world() -> Place {
    Place::whole_world(id("world"))
}

pub fn facet(tag: &str) -> Place {
    let facet = Axis::One(id(tag));
    Place { facet, ..world() }
}

#[track_caller]
pub fn lane_script<T: DeserializeOwned>(script: &str, args: &impl Serialize) -> T {
    let mut python = std::process::Command::new("python3");
    python.args(["-I", "-B", "-c", script]);
    let input = serde_json::to_vec(args).unwrap();
    let out = proofs_host::program::fed(&mut python, &input);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// Decode through the type registered for the door, including optional wire tails.
pub fn check_form(name: Name, bytes_on_wire: &[u8]) {
    struct Walk<'a>(Name, &'a [u8], usize);
    impl core_pack_api::FormWalker for Walk<'_> {
        fn bytes(&mut self, _: Name) {}

        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            if self.0 == name {
                assert_eq!(bytes(&decode::<T>(self.1)), self.1);
                self.2 += 1;
            }
        }
    }
    let mut walk = Walk(name, bytes_on_wire, 0);
    pack_gpu_jobs::forms(&mut walk);
    assert_eq!(walk.2, 1, "one registered form for {}", walk.0);
}

pub fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..ActInput::default()
    }
}

pub fn set_vault(vault: &mut Vault, key: Name, value: Value) {
    vault.put_setting(key, value);
}

pub fn vault(rents: bool, asks: Option<&str>) -> (Vault, Scope) {
    let scope = Scope::default();
    let stand_in = scope.pack(rents, asks);
    (vault_of(&scope, stand_in, Build::default(), None), scope)
}

pub fn vault_with_a_caller_of(verb: Name) -> (Vault, Scope) {
    let (caller, its_body) = calling_pack::calling(verb);
    vault_with(caller, its_body)
}

pub fn vault_with(
    pack: Declaration,
    its_body: impl CompiledBody + Send + Sync + 'static,
) -> (Vault, Scope) {
    let scope = Scope::default();
    let build = Build::default().with_pack(pack.clone(), its_body);
    let stand_in = scope.pack(false, None);
    (vault_of(&scope, stand_in, build, Some(pack)), scope)
}

/// The same with one more pack that offers and fills `port`, in a vault whose program was replaced: before, that pack
/// did neither and this one did not call it. The Owner did `prepare` then. Since, he has taken up this pack as today's
/// program links it, and not yet the other.
pub fn vault_from_before<T>(
    port: &Name,
    pack: Declaration,
    its_body: impl CompiledBody + Send + Sync + 'static,
    prepare: impl FnOnce(&mut Vault) -> T,
) -> (Vault, Scope, T) {
    let scope = Scope::default();
    let (stand_in, its_own) = scope.pack(false, None);
    let now = Build::default()
        .with_pack(declaration(), body())
        .with_pack(stand_in, its_own)
        .with_pack(pack.clone(), its_body);
    let before = now.linked_before(|was| {
        if ![&PACK, &pack.name].contains(&&was.name) {
            return;
        }
        was.version = Version::new(0, 0, 1);
        was.ports_offered.retain(|offered| offered.name != *port);
        was.ports_filled.retain(|filled| filled != port);
        was.verbs
            .retain(|verb| verb.fills.as_ref().is_none_or(|fills| fills.port != *port));
        for verb in &mut was.verbs {
            verb.ports.retain(|call| call.port != *port);
        }
    });
    let mut vault = Vault::open(before.clone());
    for pack in &before.compiled {
        vault.install(pack);
    }
    scope.known().home = Some(vault.this_machine().id);
    let prepared = prepare(&mut vault);
    vault.build = now;
    vault.reopen();
    vault.accept_upgrade(&declaration());
    (vault, scope, prepared)
}

/// The Owner sets a key at the project of `at`, in an act at that project: its value is set nowhere else.
pub fn set_project(vault: &mut Vault, at: Place, key: Name, value: Value) {
    let Axis::One(project) = at.project else {
        panic!("no project: {at:?}")
    };
    let place = SettingPlace::Project(project);
    let set = vault.owner_answer(SET, &SlotValue { key, place, value }, at);
    vault.done_or_confirmed(set, &SET);
}

fn vault_of(
    scope: &Scope,
    stand_in: (Declaration, StandIn),
    build: Build,
    more: Option<Declaration>,
) -> Vault {
    let build = build.with_pack(declaration(), body());
    let mut vault = Vault::open(build.with_pack(stand_in.0.clone(), stand_in.1));
    for pack in [declaration(), stand_in.0].iter().chain(&more) {
        vault.install(pack);
    }
    scope.known().home = Some(vault.this_machine().id);
    vault
}

pub fn serving(vault: &mut Vault) {
    vault.put_setting(keys::SCOPE_FILLED_BY, Value::Text(STAND_IN.as_str().into()));
    switch(vault, "on");
}

pub fn switch(vault: &mut Vault, execution: &'static str) {
    vault.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new(execution)));
}

/// `n` passes of both loops: the clock moves past their cadence each time.
pub fn passes(vault: &mut Vault, n: usize) {
    for _ in 0..n {
        vault.tick_after(31_000);
    }
}

pub fn seen(vault: &mut Vault, order: Id) -> OrderSeen {
    seen_at(vault, order, world())
}

pub fn seen_at(vault: &mut Vault, order: Id, at: Place) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, at)
}

/// Where a waiting order stands, as the same read tells it after the order.
pub fn stands(vault: &mut Vault, order: Id) -> OrderStands {
    let read: (OrderSeen, OrderStands) =
        vault.owner(verbs::ORDER_READ, &OrderRef { order }, world());
    read.1
}

pub fn cancel(vault: &mut Vault, order: Id) -> OrderState {
    cancel_at(vault, order, world())
}

pub fn cancel_at(vault: &mut Vault, order: Id, at: Place) -> OrderState {
    let (why, key) = (words::STOPPED, None);
    let args = CancelArgs { order, why, key };
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &args, at);
    outcome.state
}

pub fn key_of(seen: &OrderSeen, n: u16) -> Id {
    let placed = seen.placements.iter().find(|(m, _)| *m == n);
    placed.expect("the attempt is placed").1.key
}

/// Why an open order does not start on `machine`: each word with the Setting it names.
pub fn reasons(state: &OrderState, machine: Id) -> Vec<(Name, Option<Name>)> {
    let OrderState::Open { blocked, .. } = state else {
        panic!("the order is not open: {state:?}")
    };
    let own = blocked.iter().filter(|one| one.machine == Some(machine));
    own.map(|one| (one.word.clone(), one.key.clone())).collect()
}

pub fn has(state: &OrderState, word: Name) -> bool {
    matches!(state, OrderState::Open { blocked, .. } if blocked.iter().any(|one| one.word == word))
}

pub struct Rig {
    pub home: Vault,
    pub node: Vault,
    pub home_id: Id,
    pub node_id: Id,
    pub scope: Scope,
    pub boot: u64,
    pub seq: u64,
    publishes: bool,
}

pub fn capacity(total: u64, free: u64) -> Option<Capacity> {
    Some(Capacity {
        total,
        free,
        leased: 0,
        ceiling: total,
    })
}

fn load(pressure: Option<u32>, ram: Option<Capacity>, running: &[Id]) -> Load {
    Load {
        threads: capacity(16, 16),
        ram,
        unheld_mib: None,
        load_milli: None,
        pressure,
        cards: Vec::new(),
        running: running.iter().map(|key| (*key, None)).collect(),
        strengths: Vec::new(),
    }
}

/// A published reading of one machine, fresh at 1,000 ms.
pub fn snapshot(pressure: Option<u32>, ram: Option<Capacity>) -> Snapshot {
    let at = Moment(1_000);
    let (machine, membership, boot, seq) = (id("card"), 1, 1, 1);
    Snapshot {
        stamp: Stamp {
            machine,
            membership,
            boot,
            seq,
            at,
        },
        age_ms: 0,
        stale: false,
        load: load(pressure, ram, &[]),
        places: Vec::new(),
    }
}

pub fn every(period_ms: u64) -> Value {
    let first = None;
    Trigger::Every { period_ms, first }.to_value()
}

impl Rig {
    pub fn open() -> Rig {
        Rig::of(vault(false, None))
    }

    pub fn of((mut home, scope): (Vault, Scope)) -> Rig {
        home.never_ask_for_reversible_work();
        for loops in [keys::LOOP_PLACE_EVERY, keys::LOOP_SERVE_EVERY, fleet::EVERY] {
            home.put_setting(loops, every(3_600_000));
        }
        serving(&mut home);
        Self::paired(home, scope, &[REPORT, jobs::LOOP_SERVE, HISTORY, NOTE])
    }

    /// No default execution grant. The test chooses exactly which powers the node holds.
    pub fn manual(powers: &[Name]) -> Rig {
        let scope = Scope::default();
        let stand_in = scope.pack_with_launch_host(false, None, false);
        let mut home = vault_of(&scope, stand_in, Build::default(), None);
        home.never_ask_for_reversible_work();
        for key in [keys::LOOP_PLACE_EVERY, keys::LOOP_SERVE_EVERY] {
            home.put_setting(key, every(3_600_000));
        }
        home.put_setting(keys::SCOPE_FILLED_BY, Value::Text(STAND_IN.as_str().into()));
        Self::paired(home, scope, powers)
    }

    fn paired(mut home: Vault, scope: Scope, powers: &[Name]) -> Rig {
        let mut node = home.pair_a_second_machine();
        let (home_id, second) = (home.this_machine().id, node.this_machine());
        home.give(second, None, powers, Reach::Vault);
        home.give_a_full_copy(&mut node);
        Rig {
            home,
            node,
            home_id,
            node_id: second.id,
            scope,
            boot: 1,
            seq: 0,
            publishes: false,
        }
    }

    pub fn sync(&mut self) {
        // Placing deletes the wait changes that serving wrote: a copy may cross that delete on its way.
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    pub fn node_sends(&mut self, verb: Name, args: &impl Serialize, at: Place) {
        done(self.node.as_this_machine(verb.clone(), args, at), &verb);
        self.sync();
    }

    pub fn place(&mut self) -> PassReport {
        let placed = self.home.owner(jobs::LOOP_PLACE, &(), world());
        self.sync();
        placed
    }

    pub fn serve(&mut self) {
        let _: PassReport = self.home.owner(jobs::LOOP_SERVE, &(), world());
        self.serve_node();
    }

    /// The node hears what is new, serves once and tells home.
    pub fn serve_node(&mut self) -> PassReport {
        self.sync();
        let there = self.node.as_this_machine(jobs::LOOP_SERVE, &(), world());
        let report = decode(&done(there, &jobs::LOOP_SERVE).0);
        self.sync();
        report
    }

    pub fn later(&mut self, ms: u64) {
        self.home.machine.later(ms);
    }

    pub fn asked(&mut self, tag: &str, machine: Id, at: Place) -> PlaceArgs {
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &pin(tag), at);
        let machines = vec![machine];
        PlaceArgs {
            limits: Limits {
                machines,
                ..Limits::default()
            },
            retry_on: vec![words::EXITED],
            ..order_of(workload)
        }
    }

    pub fn order(&mut self, tag: &str, machine: Id, at: Place) -> Id {
        let asked = self.asked(tag, machine, at);
        let placed: OrderOutcome = self.home.owner(verbs::ORDER_PLACE, &asked, at);
        placed.order
    }

    pub fn seen(&mut self, order: Id) -> OrderSeen {
        seen(&mut self.home, order)
    }

    pub fn state(&mut self, order: Id) -> OrderState {
        self.seen(order).state.state
    }

    pub fn why(&mut self, order: Id) -> Vec<Name> {
        let reasons = reasons(&self.state(order), self.node_id);
        reasons.into_iter().map(|(word, _)| word).collect()
    }

    pub fn member(&mut self, label: &str, at: Place, powers: &[Name]) -> LetIn {
        let member = self.home.let_in(label, Some(at));
        let holder = Holder::person(member.person);
        self.home.give(holder, None, powers, Reach::At(at));
        member
    }

    pub fn sample(&mut self, running: &[Id]) -> Sample {
        self.sampled(Some(10), capacity(1_000, 900), running)
    }

    fn sampled(&mut self, pressure: Option<u32>, ram: Option<Capacity>, running: &[Id]) -> Sample {
        self.seq += 1;
        Sample {
            stamp: Stamp {
                machine: self.node_id,
                membership: 1,
                boot: self.boot,
                seq: self.seq,
                at: Moment(self.node.now()),
            },
            load: load(pressure, ram, running),
            probes: Vec::new(),
        }
    }

    pub fn report(&mut self, running: &[Id], sampled: Vec<Sampled>) {
        let told = Reported::new(self.sample(running), sampled);
        done(self.node.as_this_machine(REPORT, &told, world()), &REPORT);
    }

    /// The node's own report of its load, not published yet.
    pub fn load(&mut self, pressure: Option<u32>, ram: Option<Capacity>) {
        let told = self.sampled(pressure, ram, &[]);
        done(self.node.as_this_machine(REPORT, &told, world()), &REPORT);
    }

    pub fn measured(&mut self, pressure: Option<u32>, ram: Option<Capacity>) {
        self.load(pressure, ram);
        self.publish();
    }

    /// The pack's own job at home makes the node's last sample its published one.
    pub fn publish(&mut self) {
        self.sync();
        if !std::mem::replace(&mut self.publishes, true) {
            self.home.put_setting(fleet::EVERY, every(1_000));
        }
        self.home.tick_after(1_500);
        self.sync();
    }

    pub fn history(&mut self, ask: &HistoryAsk) -> HistoryPage {
        self.home.owner(HISTORY, ask, world())
    }

    pub fn run(&mut self, order: Id, n: u16) -> RunSeen {
        let page = self.history(&merged());
        let run = page.entries.into_iter().find_map(|entry| match entry.what {
            HistoryWhat::Run(run) if (entry.at.order, entry.at.attempt) == (order, Some(n)) => {
                Some(*run)
            }
            _ => None,
        });
        run.expect("the run is on the first page")
    }

    pub fn key(&mut self, order: Id, n: u16) -> Id {
        key_of(&self.seen(order), n)
    }

    pub fn history_of(&mut self, member: &LetIn, ask: &HistoryAsk, at: Place) -> HistoryPage {
        self.home.done_by(Some(member.key), HISTORY, ask, at)
    }
}

pub fn merged() -> HistoryAsk {
    HistoryAsk {
        of: HistoryOf::Merged,
        ..HistoryAsk::default()
    }
}

/// The pack's body called on a Store in memory, with no vault and no port: for what a crossing of two acts does, and
/// for rows no verb writes or loses.
pub struct Rows {
    pub store: Store,
    pub write: WriteHandle,
    pub at: u64,
    pub settings: BTreeMap<Name, Value>,
    pub who: Id,
    /// The machine and the Owner the core names, where the test has them. That Owner set whatever Setting is not at
    /// its default.
    pub known: Option<(Id, Id)>,
    pub relayed: bool,
    serial: u64,
}

impl Rows {
    pub fn new(rows: impl IntoIterator<Item = (RowKey, Row)>) -> Rows {
        let (store, mut write) = Store::open_in_memory();
        let ops = rows.into_iter().map(|(key, row)| Op::Put { key, row });
        let ops = ops.collect();
        let expects = Vec::new();
        write.apply(Change { expects, ops }).unwrap();
        let settings = declaration().keys.into_iter();
        Rows {
            store,
            write,
            at: 1,
            settings: settings.map(|key| (key.name, key.default)).collect(),
            who: id("writer"),
            known: None,
            relayed: false,
            serial: 0,
        }
    }

    pub fn copy(&self) -> Rows {
        let now = self.store.snapshot();
        let rows = now.raw_rows().map(|(key, row)| (key.clone(), row.clone()));
        Rows {
            at: self.at,
            settings: self.settings.clone(),
            who: self.who,
            known: self.known,
            relayed: self.relayed,
            serial: self.serial,
            ..Rows::new(rows)
        }
    }

    pub fn call(
        &self,
        who: Holder,
        at: Place,
        verb: Name,
        args: &impl Serialize,
    ) -> Result<Answer, Refusal> {
        self.call_for(who, who, at, verb, args)
    }

    pub fn call_for(
        &self,
        actor: Holder,
        for_whom: Holder,
        place: Place,
        verb: Name,
        args: &impl Serialize,
    ) -> Result<Answer, Refusal> {
        let cx = ActContext {
            actor,
            for_whom,
            place,
            at: Moment(self.at),
            act: id(&format!("act {}", self.serial)),
            settings: self.settings.clone(),
            scope: ScopeValue::nothing(actor.id, Moment(self.at)),
        };
        let input = frame(bytes(args)).encode();
        body().call(&verb, &cx, &self.store.snapshot(), &input, &Alone(self))
    }

    /// The whole batch, or none of it when a row it read has changed.
    pub fn apply(&mut self, batch: Batch) -> Result<(), Refusal> {
        self.serial += 1;
        let stamp = RowStamp {
            who: self.who,
            when: Moment(self.at),
            basis: id(&self.serial.to_string()),
            machine: self.who,
        };
        let change = Change::from_batch(batch, &stamp);
        self.write.apply(change).map(drop)
    }

    pub fn run<T: DeserializeOwned>(
        &mut self,
        who: Holder,
        at: Place,
        verb: Name,
        args: &impl Serialize,
    ) -> T {
        let answer = self.call(who, at, verb, args).unwrap();
        self.apply(answer.batch).unwrap();
        decode(&answer.output)
    }

    pub fn tell(&mut self, machine: &Machine) {
        #[derive(Serialize)]
        struct Observed {
            scope: Name,
            ack: Option<Id>,
        }
        let Machine { offer, report, .. } = machine;
        let own = offer.facts.machine;
        self.who = own;
        if machine.reports {
            self.put(HEAD, own, report);
        }
        let offered = row(RowKey::by_id(kinds::OFFER, own), offer);
        // Whatever mark the settings hold is the Owner's.
        let mark = |key: &Name| match self.settings[key].as_int() {
            Some(mark) => VerifiedMark::Owner(mark as u64),
            None => VerifiedMark::NotSet,
        };
        let marks = AdmissionRecord::Policy(PolicyObservation {
            machine: own,
            offer_seen_at: offer.seen_at,
            offer_hash: BlobHash::of(&offered.body),
            generation: machine.reports.then(|| Generation::of(&report.stamp)),
            measured: machine.reports,
            marks: EffectiveMarks {
                pressure_high_permille: mark(&keys::MACHINE_PRESSURE_HIGH_PERMILLE),
                free_floor_permille: mark(&keys::MACHINE_FREE_FLOOR_PERMILLE),
                ..EffectiveMarks::defaults()
            },
            origins: MarkOrigins::default(),
        });
        let mut pass = Batch::new();
        if machine.offers {
            pass = pass.put(offered);
        }
        if machine.offers && machine.marks {
            pass = pass.put(row(RowKey::by_id(ADMISSION, own), &marks));
        }
        self.apply(pass).unwrap();
        if machine.acks {
            let (scope, ack) = (STAND_IN, None);
            self.put(kinds::DRAIN_ACK, own, &Observed { scope, ack });
        }
        if machine.boxed {
            self.put(kinds::BOX, own, &gone_box(own));
        }
        if let Some(hold_until) = machine.refused {
            let held = Cooldown {
                machine: own,
                refused: Refused::Start,
                account: None,
                seen_at: offer.seen_at,
                hold_until,
            };
            let key = [&own.to_stored()[..], b"/"].concat();
            let held = row(RowKey::new(COOLDOWN, key), &held);
            self.apply(Batch::new().put(held)).unwrap();
        }
        let trees = cache::Sample {
            stamp: report.stamp.clone(),
            roots: machine.trees.iter().map(warm_root).collect(),
            served: None,
        };
        let told = self.call(Holder::machine(own), world(), cache::REPORT, &trees);
        self.apply(told.unwrap().batch).unwrap();
    }

    fn put(&mut self, table: Name, machine: Id, form: &impl Serialize) {
        let row = row(RowKey::by_id(table, machine), form);
        self.apply(Batch::new().put(row)).unwrap();
    }
}

fn row(key: RowKey, form: &impl Serialize) -> Draft {
    let kind = key.table.clone();
    Draft::in_form(key, kind, world(), form).unwrap()
}

#[derive(Clone, Debug)]
pub struct Machine {
    pub offer: OfferRow,
    pub report: Snapshot,
    pub offers: bool,
    pub reports: bool,
    /// The pass that made the offer left the marks it went by, and which scope it saw.
    pub marks: bool,
    pub acks: bool,
    /// The warm trees on its disks: the lane of each, and the name an order wishes for it by.
    pub trees: Vec<(&'static str, &'static str)>,
    pub boxed: bool,
    /// A carrier saw it refuse a start, and holds work off it until then.
    pub refused: Option<Moment>,
}

pub fn offered(facts: ScopeFacts, seen_at: Moment) -> OfferRow {
    OfferRow {
        facts,
        execution: Name::new("on"),
        network: vec![],
        roles: vec![],
        accepts: Name::new("any"),
        keep_free: KeepFree::default(),
        drain_cleared_at: None,
        rented: None,
        seen_at,
    }
}

impl Machine {
    /// An idle one with two cards that takes any work, measured a second ago. It maps a scratch in each of the lanes
    /// `a` and `b`.
    pub fn idle(machine: Id, now: Moment) -> Machine {
        let mut told = facts(machine);
        told.devices = vec![card("gpu0", None), card("gpu1", None)];
        told.bounds.push(BOUND);
        let mut report = snapshot(Some(10), capacity(64_000, 64_000));
        let at = Moment(now.0 - 1_000);
        (report.stamp.machine, report.stamp.at) = (machine, at);
        let mapped = ["a", "b"].map(|lane| Disk {
            mount: scratch(lane),
            reserve: 0,
            at,
            age_ms: 0,
            state: State::Known(reading(200, 150), false),
        });
        report.places = mapped.into();
        Machine {
            offer: offered(told, now),
            report,
            offers: true,
            reports: true,
            marks: true,
            acks: true,
            trees: Vec::new(),
            boxed: false,
            refused: None,
        }
    }

    pub fn id(&self) -> Id {
        self.offer.facts.machine
    }
}

pub fn scratch(lane: &str) -> Mount {
    Mount {
        id: id(&format!("the scratch of {lane}")),
        role: SCRATCH,
        volume: id(&format!("the volume of {lane}")),
        lane: facet(lane),
        floor: 0,
        booked: 0,
        quota: None,
    }
}

pub fn reading(total: u64, free: u64) -> Reading {
    Reading {
        total,
        free,
        used: total - free,
        folders: Vec::new(),
    }
}

fn warm_root((lane, name): &(&str, &str)) -> Root {
    let tree = Tree {
        key: cache::key(name),
        generation: 1,
        stage: Stage::Ready,
        charge: Some(1),
        made_at: Moment(1),
        last_use: Moment(1),
        uses: 1,
        live: 0,
        bookings: 0,
        kept: false,
    };
    Root {
        id: id(&format!("the root of {name} in {lane}")),
        volume: id(&format!("the volume of {lane}")),
        lane: facet(lane),
        trees: Some(vec![tree]),
    }
}

/// The box that `machine` was. It is gone, so no loop asks its provider about it; its row still names the machine.
fn gone_box(machine: Id) -> BoxRow {
    BoxRow {
        provider: STAND_IN,
        account: id("account"),
        line: id("line"),
        order: id("rented for"),
        n: 1,
        state: BoxState::Gone,
        resource: None,
        machine: Some(machine),
        ends_at: Moment(1),
        keep_until: None,
        rate: RATE,
        quote: RATE,
        hold: None,
        up_told: Some(true),
        let_go_owed: false,
        rented_at: None,
        downs: 0,
        down_at: None,
    }
}

static KEYS: LazyLock<BTreeMap<Name, KeyDecl>> = LazyLock::new(|| {
    let keys = declaration().keys.into_iter();
    keys.map(|key| (key.name.clone(), key)).collect()
});

/// The core of a body on rows alone: it names the machine and the Owner, and what the Owner set. Every other call
/// fails the test.
struct Alone<'a>(&'a Rows);

impl CoreCalls for Alone<'_> {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no {verb}")))
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        let untold = || Refusal::new(words::NO_SUCH_ENTRY, "this core tells of no Owners");
        let known = self.0.known;
        known.map(|(_, owner)| vec![owner]).ok_or_else(untold)
    }
    fn called_by_a_body(&self) -> bool {
        self.0.relayed
    }
    fn setting_origin(&self, key: &Name) -> Result<SettingOrigin, Refusal> {
        let who = Holder::person(self.owners()?[0]);
        let (declared, value) = (&KEYS[key], self.0.settings[key].clone());
        let set = SigningAct {
            act: id("the Owner sets it"),
            at: Moment(1),
            who,
        };
        let changed = value != declared.default;
        Ok(SettingOrigin {
            value,
            mark: declared.set_by,
            acts: changed.then_some(set).into_iter().collect(),
        })
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    /// As the Gate answers it: the call names no filler and no other place, and the request is read.
    fn call_port(&self, call: &PortCall, asked: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        let identity = PortCall::new(gate_facts::PORT, gate_facts::HOME_IDENTITY);
        match self.0.known {
            Some((machine, _)) if *call == identity => {
                HomeIdentityRequest::read(asked).expect("the Gate reads the request");
                let vault = Some(id("vault"));
                PortAnswer::Answered(HomeIdentityAnswer { vault, machine }.encode())
            }
            _ => panic!("no port here: {}", call.port),
        }
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!()
    }
}
