//! Two paired machines that run what is placed on them under a scope kept in memory: the runs whose notes,
//! measurements and history the tests of this pack and of the base host read. No loop runs by itself: a test calls
//! each pass.

use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version, read_input,
};
use pack_gpu_jobs::fleet::history::{
    HISTORY, HistoryAsk, HistoryOf, HistoryPage, HistoryWhat, NOTE, RunSeen,
};
use pack_gpu_jobs::fleet::measured::{Reported, Sampled};
use pack_gpu_jobs::fleet::snapshot::{Capacity, Load, Sample, Stamp};
use pack_gpu_jobs::fleet::{self, REPORT};
use pack_gpu_jobs::forms::{
    End, Limits, NETWORK_NONE, OrderClass, OrderOutcome, OrderRef, OrderSeen, PlaceArgs,
    REQUIRE_DEFAULT, Request, RunningHere, ScopeFacts, ScopeKey, ScopeLaunch, ScopeSignal,
    ScopeState, Wait, Wishes, WorkloadPin, WorkloadRef, names as form,
};
use pack_gpu_jobs::{body, declaration, jobs, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

const SCOPE: Name = Name::new("run-scope");
const SCOPE_FORM: Name = Name::new("run-scope.form");
const SET: Name = Name::new("setting.set");

pub fn id(tag: &str) -> Id {
    Id::of(Purpose::new("gpu.test_runs"), &[tag.as_bytes()])
}

/// The place both loops are called at: it holds every other place of a test.
pub fn world() -> Place {
    Place::whole_world(id("world"))
}

/// One part of that world: who is let in there is shown nothing of another.
pub fn facet(tag: &str) -> Place {
    let facet = Axis::One(id(tag));
    Place { facet, ..world() }
}

/// What each machine's scope knows, by machine and key.
#[derive(Clone, Default)]
pub struct Scope(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    /// The machine that serves when a person calls the pass by hand.
    home: Option<Id>,
    runs: BTreeMap<(Id, Id), ScopeState>,
}

impl Scope {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap()
    }

    /// The run under `key` ends so; its machine's next pass reads it.
    pub fn end(&self, machine: Id, key: Id, cause: Name, exit: Option<i32>, occupied_ms: u64) {
        let end = End {
            cause,
            occupied_ms,
            exit,
            checkpoint: None,
        };
        let outputs = Vec::new();
        let ended = ScopeState::Ended { end, outputs };
        let before = self.known().runs.insert((machine, key), ended);
        assert!(
            matches!(before, Some(ScopeState::Running { .. })),
            "only a run that goes on ends: {before:?}"
        );
    }

    fn answer(&self, op: &str, machine: Id, args: &[u8]) -> Vec<u8> {
        let mut known = self.known();
        let key = || read::<ScopeKey>(args).key;
        let state = match op {
            "describe" => return bytes(&facts(machine, &known)),
            "output" => return bytes(&Vec::<u8>::new()),
            "launch" => {
                let ask: ScopeLaunch = read(args);
                let cutoff_at = ask.cutoff_at;
                let running = ScopeState::Running { cutoff_at };
                known.runs.insert((machine, ask.key), running.clone());
                Some(running)
            }
            "stop" => {
                known.runs.insert((machine, key()), ScopeState::Stopping);
                Some(ScopeState::Stopping)
            }
            "forget" => {
                known.runs.remove(&(machine, key()));
                None
            }
            "signal" => {
                let ask: ScopeSignal = read(args);
                known.runs.get(&(machine, ask.key)).cloned()
            }
            _ => known.runs.get(&(machine, key())).cloned(),
        };
        bytes(&state.unwrap_or(ScopeState::NotKnown))
    }
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn read<T: DeserializeOwned>(args: &[u8]) -> T {
    postcard::from_bytes(args).unwrap()
}

fn facts(machine: Id, known: &Known) -> ScopeFacts {
    let own = known.runs.iter().filter(|((on, _), _)| *on == machine);
    let (mut running, mut ended) = (Vec::new(), Vec::new());
    for ((_, key), state) in own {
        match state {
            ScopeState::Ended { .. } => ended.push(*key),
            ScopeState::Running { cutoff_at } => running.push(RunningHere {
                key: *key,
                cutoff_at: *cutoff_at,
            }),
            _ => {}
        }
    }
    ScopeFacts {
        machine,
        scopes: vec![SCOPE_FORM],
        bounds: [REQUIRE_DEFAULT, scope_bounds::MINIMUM_CONTRACT].concat(),
        tools: Vec::new(),
        warm: Vec::new(),
        devices: Vec::new(),
        threads_total: 16,
        threads_free: 16,
        memory_total_mib: 64_000,
        memory_free_mib: 64_000,
        disk_free_mib: 100_000,
        running,
        ended,
        ready: true,
        drained_since: None,
    }
}

struct ScopeBody {
    decl: Declaration,
    scope: Scope,
}

fn scope_pack(scope: Scope) -> (Declaration, ScopeBody) {
    let entry = |op: &str| Name::parse(&format!("{SCOPE}.{op}")).unwrap();
    let rows = entry("rows");
    let mut d = Declaration::new(SCOPE, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: rows.clone(),
        guarded: false,
    }];
    let reads = [
        (
            "describe",
            ports::SCOPE_DESCRIBE,
            form::NOTHING,
            form::SCOPE_FACTS,
        ),
        (
            "look_up",
            ports::SCOPE_LOOK_UP,
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        ),
        (
            "output",
            ports::SCOPE_OUTPUT,
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        ),
    ];
    let writes = [
        ("launch", ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH),
        ("stop", ports::SCOPE_STOP, form::SCOPE_KEY),
        ("signal", ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL),
        ("forget", ports::SCOPE_FORGET, form::SCOPE_KEY),
    ];
    let reads = reads
        .map(|(op, of, ask, told)| VerbDecl::read(entry(op), ask, told).filling(ports::SCOPE, of));
    let writes = writes.map(|(op, of, ask)| {
        let effects = std::slice::from_ref(&rows);
        let undo = Undo::Unstated;
        let state = form::SCOPE_STATE;
        VerbDecl::write(entry(op), ask, state, REVERSIBLE_WORK, undo, effects)
            .filling(ports::SCOPE, of)
    });
    d.verbs = reads.into_iter().chain(writes).collect();
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
    let body = ScopeBody {
        decl: d.clone(),
        scope,
    };
    (d, body)
}

impl CompiledBody for ScopeBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.decl.verbs.iter().find(|verb| &verb.name == name);
        let args = read_input(verb.unwrap(), &cx.place, input)?.args;
        let machine = match cx.actor.kind {
            HolderKind::Machine => cx.actor.id,
            _ => self.scope.known().home.unwrap(),
        };
        let op = name.as_str().rsplit('.').next().unwrap();
        Ok(Answer {
            output: self.scope.answer(op, machine, &args),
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

pub struct Rig {
    pub home: Vault,
    pub node: Vault,
    pub home_id: Id,
    pub node_id: Id,
    pub scope: Scope,
    seq: u64,
}

pub fn set_vault(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &SET);
}

impl Rig {
    pub fn open() -> Rig {
        let scope = Scope::default();
        let (scope_decl, scope_body) = scope_pack(scope.clone());
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(scope_decl.clone(), scope_body);
        let mut home = Vault::open(build);
        home.install(&declaration());
        home.install(&scope_decl);
        home.never_ask_for_reversible_work();
        let slow = Trigger::Every {
            period_ms: 3_600_000,
            first: None,
        };
        for loops in [keys::LOOP_PLACE_EVERY, keys::LOOP_SERVE_EVERY, fleet::EVERY] {
            set_vault(&mut home, loops, slow.to_value());
        }
        let filler = Value::Text(SCOPE.as_str().into());
        set_vault(&mut home, keys::SCOPE_FILLED_BY, filler);
        let on = Value::Name(Name::new("on"));
        set_vault(&mut home, keys::MACHINE_EXECUTION, on);
        let mut node = home.pair_a_second_machine();
        let (home_id, second) = (home.this_machine().id, node.this_machine());
        scope.known().home = Some(home_id);
        let powers = [REPORT, jobs::LOOP_SERVE, HISTORY, NOTE];
        home.give(second, None, &powers, Reach::Vault);
        home.give_a_full_copy(&mut node);
        Rig {
            home,
            node,
            home_id,
            node_id: second.id,
            scope,
            seq: 0,
        }
    }

    /// The two machines tell each other all they have.
    pub fn sync(&mut self) {
        // Placing deletes the wait changes that serving wrote: a copy may cross that delete on its way.
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    /// One placing pass at home, told to the other machine.
    pub fn place(&mut self) {
        let placed = self.home.owner_answer(jobs::LOOP_PLACE, &(), world());
        done(placed, &jobs::LOOP_PLACE);
        self.sync();
    }

    /// One serving pass on each machine, told to the other.
    pub fn serve(&mut self) {
        let here = self.home.owner_answer(jobs::LOOP_SERVE, &(), world());
        done(here, &jobs::LOOP_SERVE);
        let there = self.node.as_this_machine(jobs::LOOP_SERVE, &(), world());
        done(there, &jobs::LOOP_SERVE);
        self.sync();
    }

    /// Both machines' clock moves on.
    pub fn later(&mut self, ms: u64) {
        self.home.machine.later(ms);
    }

    /// An order of a workload of its own, for `machine` alone.
    pub fn asked(&mut self, tag: &str, machine: Id, at: Place) -> PlaceArgs {
        let WorkloadRef { workload } = self.home.owner(verbs::WORKLOAD_PIN, &pin(tag), at);
        PlaceArgs {
            workload,
            request: None,
            cutoff_ms: None,
            limits: Limits {
                machines: vec![machine],
                ..Limits::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Open,
            retry_on: vec![words::EXITED],
            rent_from: None,
            after: None,
            output_to: None,
        }
    }

    pub fn order(&mut self, tag: &str, machine: Id, at: Place) -> Id {
        let asked = self.asked(tag, machine, at);
        let placed: OrderOutcome = self.home.owner(verbs::ORDER_PLACE, &asked, at);
        placed.order
    }

    /// One who may call `powers` at `at` and is a member there.
    pub fn member(&mut self, label: &str, at: Place, powers: &[Name]) -> LetIn {
        let member = self.home.let_in(label, Some(at));
        let holder = Holder::person(member.person);
        self.home.give(holder, None, powers, Reach::At(at));
        member
    }

    /// A sample of the node now: it has room, and `running` are the keys it runs.
    pub fn sample(&mut self, running: &[Id]) -> Sample {
        self.seq += 1;
        let ram = Capacity {
            total: 1_000,
            free: 900,
            leased: 0,
            ceiling: 1_000,
        };
        Sample {
            stamp: Stamp {
                machine: self.node_id,
                membership: 1,
                boot: 1,
                seq: self.seq,
                at: Moment(self.node.now()),
            },
            load: Load {
                threads: None,
                ram: Some(ram),
                unheld_mib: None,
                load_milli: None,
                pressure: Some(10),
                cards: Vec::new(),
                running: running.iter().map(|key| (*key, None)).collect(),
                strengths: Vec::new(),
            },
            probes: Vec::new(),
        }
    }

    /// The node's own report: the keys it runs, and what its sampler measured.
    pub fn report(&mut self, running: &[Id], sampled: Vec<Sampled>) {
        let told = Reported::new(self.sample(running), sampled);
        let told = self.node.as_this_machine(REPORT, &told, world());
        done(told, &REPORT);
    }

    /// The pack's own job at home makes the node's last sample its published one.
    pub fn publish(&mut self) {
        self.sync();
        let every = Trigger::Every {
            period_ms: 1_000,
            first: None,
        };
        set_vault(&mut self.home, fleet::EVERY, every.to_value());
        self.home.tick_after(1_500);
        self.sync();
    }

    /// The history as the Owner reads it at home.
    pub fn history(&mut self, ask: &HistoryAsk) -> HistoryPage {
        self.home.owner(HISTORY, ask, world())
    }

    /// Attempt `n` of `order` as the merged history tells it to the Owner.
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

    /// The key attempt `n` of `order` runs under.
    pub fn key(&mut self, order: Id, n: u16) -> Id {
        let ask = OrderRef { order };
        let seen: OrderSeen = self.home.owner(verbs::ORDER_READ, &ask, world());
        let placed = seen.placements.into_iter().find(|(m, _)| *m == n);
        placed.expect("the attempt is placed").1.key
    }

    /// The history as `member` reads it at `at`.
    pub fn history_of(&mut self, member: &LetIn, ask: &HistoryAsk, at: Place) -> HistoryPage {
        let told = self.home.call_as(&member.key, HISTORY, ask, at);
        decode(&done(told, &HISTORY).0)
    }
}

/// The runs of every machine, with no filter.
pub fn merged() -> HistoryAsk {
    HistoryAsk {
        of: HistoryOf::Merged,
        ..HistoryAsk::default()
    }
}

pub fn pin(tag: &str) -> WorkloadPin {
    WorkloadPin {
        spec: tag.as_bytes().to_vec(),
        scope_form: SCOPE_FORM,
        args: Vec::new(),
        request: Request::default(),
        network: NETWORK_NONE,
        require: Vec::new(),
        outputs: Vec::new(),
        retry_safe: true,
        resumable: false,
    }
}
