//! A graceful and a force stop of a GPU job, from the request to the unit seen empty: the pack's own verbs and loops
//! in a real, disposable vault behind the Gate. The scope is a backend of this file. It runs each job's unit on the
//! vault's own clock, does to it what it is asked and nothing else, and keeps every request as it came.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form as stored_form;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::forms::{
    AttemptPhase, AttemptRow, CancelArgs, CancelRequest, CancelRow, CancelSeen, CheckpointSeen,
    DeviceClaim, DeviceFacts, End, Limits, NETWORK_NONE, OrderClass, OrderOutcome, OrderRef,
    OrderSeen, OrderState, PlaceArgs, REQUIRE_DEFAULT, Request, RunningHere, ScopeFacts, ScopeKey,
    ScopeLaunch, ScopeSeen, ScopeSignal, ScopeState, ScopeStop, ScopeTold, Sharing, Signal,
    StopKind, Wait, Wishes, WorkloadPin, WorkloadRef, names as form,
};
use pack_gpu_jobs::{body, declaration, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, Vault, done, refused};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const SCOPE: &str = "stop-bench";
/// The form of a workload that runs as one unit of the Linux host: its spec pins the job's own grace.
const UNIT_FORM: Name = Name::new("linux-scope.form.unit");
/// One pass of the loops, just past their cadence.
const PASS: u64 = 31_000;
/// A grace no test waits out.
const LONG: u64 = 3_600_000;

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("gpu.test_stop"), &[tag.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(id("world"))
}

fn enc<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

// ---- the backend ----

/// How a workload takes what it is told.
#[derive(Clone, Copy)]
struct Manner {
    /// It has a complete checkpoint this long after it was told to write one; `None`: it writes none.
    writes_in: Option<u64>,
    /// It ends when it is told to (TERM); else it ignores that.
    ends_when_told: bool,
}

const POLITE: Manner = Manner {
    writes_in: Some(40_000),
    ends_when_told: true,
};
const DEAF: Manner = Manner {
    writes_in: None,
    ends_when_told: false,
};

/// One job's unit: what the backend was asked for it, and when.
struct Unit {
    args: Vec<String>,
    grace_ms: u64,
    cutoff_at: Option<Moment>,
    signals: Vec<(u64, Signal)>,
    /// Every stop as its bytes came, the refused ones too.
    stops: Vec<(u64, Vec<u8>)>,
    checkpoint: Option<CheckpointSeen>,
    told_to_end: Option<u64>,
    killed: Option<u64>,
    stopped_by: Option<StopKind>,
    /// The moment the whole unit was seen empty.
    empty: Option<u64>,
}

struct Bench {
    manner: Manner,
    /// It refuses every stop: nothing reaches the unit.
    refuses_stops: bool,
    /// It takes a stop, but the unit does not get empty.
    unit_stays: bool,
    /// It cannot tell at once what became of a stop, as a scope whose stop leaves the vault: the next look-up tells.
    unsure: bool,
    /// It is a scope of before the kinds: it reads a stop as a bare key and tells nothing beside the state.
    old: bool,
    units: BTreeMap<Id, Unit>,
}

#[derive(Clone)]
struct Scope(Arc<Mutex<Bench>>);

impl Unit {
    /// Brings the unit to the moment `now`: a checkpoint it was told to write is complete, a unit told to end has
    /// ended or, its grace passed, is killed.
    fn run_to(&mut self, now: u64, manner: Manner, stays: bool) {
        let told = self.signals.iter().find_map(|(at, signal)| {
            let wrote_at = at + manner.writes_in?;
            matches!(signal, Signal::Checkpoint(_)).then_some(wrote_at)
        });
        let alive_at = |at: u64, unit: &Unit| {
            unit.killed.is_none_or(|killed| at <= killed)
                && unit.empty.is_none_or(|empty| at <= empty)
        };
        if let Some(at) = told.filter(|at| *at <= now && alive_at(*at, self)) {
            self.checkpoint = Some(CheckpointSeen {
                digest: BlobHash::of(&at.to_be_bytes()),
                at: Moment(at),
            });
        }
        if let Some(at) = self.told_to_end
            && !manner.ends_when_told
            && self.killed.is_none()
            && now >= at + self.grace_ms
        {
            self.killed = Some(at + self.grace_ms);
        }
        let ends = self
            .killed
            .or(self.told_to_end.filter(|_| manner.ends_when_told));
        if !stays && self.empty.is_none() {
            self.empty = ends;
        }
    }

    fn state(&self) -> ScopeState {
        match (self.empty, self.stopped_by) {
            (Some(_), _) => ScopeState::Ended {
                end: End {
                    cause: words::STOPPED,
                    occupied_ms: 1_000,
                    exit: None,
                    checkpoint: self.checkpoint.map(|seen| seen.digest),
                },
                outputs: Vec::new(),
            },
            (None, Some(_)) => ScopeState::Stopping,
            (None, None) => ScopeState::Running {
                cutoff_at: self.cutoff_at,
            },
        }
    }
}

impl Scope {
    fn new(manner: Manner) -> Scope {
        Scope(Arc::new(Mutex::new(Bench {
            manner,
            refuses_stops: false,
            unit_stays: false,
            unsure: false,
            old: false,
            units: BTreeMap::new(),
        })))
    }

    fn with<T>(&self, act: impl FnOnce(&mut Bench) -> T) -> T {
        act(&mut self.0.lock().expect("no test panicked with it"))
    }

    fn unit<T>(&self, key: Id, read: impl FnOnce(&Unit) -> T) -> T {
        self.with(|bench| read(bench.units.get(&key).expect("a launched unit")))
    }

    fn signals(&self, key: Id) -> Vec<(u64, Signal)> {
        self.unit(key, |unit| unit.signals.clone())
    }

    /// The stops asked for the key: each with its moment and its kind, `None` where the bytes name none.
    fn stops(&self, key: Id) -> Vec<(u64, Option<StopKind>)> {
        self.unit(key, |unit| {
            let read = |bytes: &[u8]| postcard::from_bytes::<ScopeStop>(bytes).expect("a stop");
            unit.stops
                .iter()
                .map(|(at, bytes)| (*at, read(bytes).kind))
                .collect()
        })
    }
}

struct ScopeBody {
    decl: Declaration,
    scope: Scope,
}

fn scope_pack(scope: Scope) -> (Declaration, ScopeBody) {
    let entry = |last: &str| Name::parse(&format!("{SCOPE}.{last}")).expect("a name");
    let rows = entry("rows");
    let mut d = Declaration::new(Name::new(SCOPE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: rows.clone(),
        guarded: false,
    }];
    let read = |last: &str, op: Name, ask: Name, answer: Name| {
        VerbDecl::read(entry(last), ask, answer).filling(ports::SCOPE, op)
    };
    let write = |last: &str, op: Name, ask: Name| {
        let effects = std::slice::from_ref(&rows);
        let class = classes::REVERSIBLE_WORK;
        let verb = VerbDecl::write(
            entry(last),
            ask,
            form::SCOPE_STATE,
            class,
            Undo::Unstated,
            effects,
        );
        verb.filling(ports::SCOPE, op)
    };
    d.verbs = vec![
        read(
            "describe",
            ports::SCOPE_DESCRIBE,
            form::NOTHING,
            form::SCOPE_FACTS,
        ),
        read(
            "look_up",
            ports::SCOPE_LOOK_UP,
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        ),
        read(
            "output",
            ports::SCOPE_OUTPUT,
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        ),
        write("launch", ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH),
        write("stop", ports::SCOPE_STOP, form::SCOPE_KEY),
        write("signal", ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL),
        write("forget", ports::SCOPE_FORGET, form::SCOPE_KEY),
    ];
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.power.clone()).collect();
    let decl = d.clone();
    (d, ScopeBody { decl, scope })
}

impl Bench {
    fn describe(&self) -> ScopeFacts {
        let live: Vec<RunningHere> = self
            .units
            .iter()
            .filter(|(_, unit)| unit.empty.is_none())
            .map(|(key, unit)| RunningHere {
                key: *key,
                cutoff_at: unit.cutoff_at,
            })
            .collect();
        ScopeFacts {
            machine: id("machine"),
            scopes: vec![UNIT_FORM],
            bounds: [REQUIRE_DEFAULT, scope_bounds::MINIMUM_CONTRACT].concat(),
            tools: Vec::new(),
            warm: Vec::new(),
            devices: vec![DeviceFacts {
                id: "gpu0".into(),
                kind: Name::new("gpu"),
                memory_mib: 24_000,
                features: Vec::new(),
                held_by: live.first().map(|unit| unit.key),
                busy_until: None,
            }],
            threads_total: 16,
            threads_free: 16,
            memory_total_mib: 64_000,
            memory_free_mib: 64_000,
            disk_free_mib: 100_000,
            running: live,
            ended: Vec::new(),
            ready: true,
            drained_since: None,
        }
    }

    fn launch(&mut self, ask: ScopeLaunch) -> ScopeState {
        #[derive(Deserialize)]
        struct UnitSpec {
            _entry: String,
            _pin: ContentHash,
            _inputs: Vec<(String, ContentHash)>,
            _tasks: u32,
            grace_ms: u64,
        }
        let spec: UnitSpec = postcard::from_bytes(&ask.spec).expect("a unit's spec");
        let unit = self.units.entry(ask.key).or_insert(Unit {
            args: ask.args,
            grace_ms: spec.grace_ms,
            cutoff_at: ask.cutoff_at,
            signals: Vec::new(),
            stops: Vec::new(),
            checkpoint: None,
            told_to_end: None,
            killed: None,
            stopped_by: None,
            empty: None,
        });
        unit.state()
    }

    fn stop(&mut self, now: u64, bytes: &[u8]) -> Result<ScopeState, Refusal> {
        let ask = if self.old {
            // A scope of before the kinds reads the whole request as a key and refuses any other bytes.
            let old: ScopeKey = postcard::from_bytes(bytes).expect("a key");
            assert_eq!(enc(&old), bytes, "an old scope is asked in the old bytes");
            ScopeStop {
                key: old.key,
                kind: None,
            }
        } else {
            postcard::from_bytes(bytes).expect("a stop")
        };
        let (refuses, manner, stays) = (self.refuses_stops, self.manner, self.unit_stays);
        let unit = self.units.get_mut(&ask.key).expect("a launched unit");
        unit.stops.push((now, bytes.to_vec()));
        if refuses {
            return Err(Refusal::new(words::NO_SCOPE, "no stop reaches the unit"));
        }
        let kind = ask.kind.unwrap_or_default();
        unit.stopped_by = unit.stopped_by.max(Some(kind));
        match kind {
            StopKind::Graceful => unit.told_to_end = unit.told_to_end.or(Some(now)),
            StopKind::Force => unit.killed = unit.killed.or(Some(now)),
        }
        unit.run_to(now, manner, stays);
        let state = unit.state();
        Ok(if self.unsure {
            ScopeState::CannotTell
        } else {
            state
        })
    }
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
        let verb = verb.expect("a verb of the bench");
        let args = core_pack_api::read_input(verb, &cx.place, input)?.args;
        let now = cx.at.0;
        let output = self.scope.with(|bench| -> Result<Vec<u8>, Refusal> {
            let (manner, stays) = (bench.manner, bench.unit_stays);
            for unit in bench.units.values_mut() {
                unit.run_to(now, manner, stays);
            }
            let key_of = |bytes: &[u8]| postcard::from_bytes::<ScopeKey>(bytes).expect("a key").key;
            Ok(
                match name.as_str().rsplit('.').next().expect("an operation") {
                    "describe" => enc(&bench.describe()),
                    "launch" => enc(&bench.launch(postcard::from_bytes(&args).expect("a launch"))),
                    "stop" => enc(&bench.stop(now, &args)?),
                    "signal" => {
                        let ask: ScopeSignal = postcard::from_bytes(&args).expect("a signal");
                        let unit = bench.units.get_mut(&ask.key).expect("a launched unit");
                        unit.signals.push((now, ask.signal));
                        enc(&unit.state())
                    }
                    "look_up" => match bench.units.get(&key_of(&args)) {
                        None => enc(&ScopeState::NotKnown),
                        Some(unit) if bench.old => enc(&unit.state()),
                        Some(unit) => enc(&ScopeSeen {
                            state: unit.state(),
                            told: Some(ScopeTold {
                                stop: unit.stopped_by,
                                checkpoint: unit.checkpoint,
                            }),
                        }),
                    },
                    "forget" => enc(&ScopeState::NotKnown),
                    _ => Vec::new(),
                },
            )
        })?;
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

// ---- the vault ----

fn opened(scope: &Scope) -> Vault {
    let (bench, bench_body) = scope_pack(scope.clone());
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(bench.clone(), bench_body);
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&bench);
    for (key, value) in [
        (keys::SCOPE_FILLED_BY, Value::Text(SCOPE.into())),
        (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
    ] {
        let set = vault.set(None, key, value);
        vault.done_or_confirmed(set, &Name::new("setting.set"));
    }
    vault
}

/// A workload that claims the one device, with its own grace.
fn workload(resumable: bool, grace_ms: u64, args: &[String]) -> WorkloadPin {
    let no_inputs: Vec<(String, ContentHash)> = Vec::new();
    WorkloadPin {
        spec: enc(&("train", ContentHash([7; 32]), no_inputs, 1u32, grace_ms)),
        scope_form: UNIT_FORM,
        args: args.to_vec(),
        request: Request {
            threads: 4,
            memory_mib: 8_000,
            disk_mib: 1_000,
            devices: vec![DeviceClaim {
                kind: Name::new("gpu"),
                count: 1,
                memory_mib: 16_000,
                features: Vec::new(),
                sharing: Sharing::Exclusive,
            }],
            tools: Vec::new(),
            whole_machine: false,
        },
        network: NETWORK_NONE,
        require: Vec::new(),
        outputs: Vec::new(),
        retry_safe: true,
        resumable,
    }
}

fn placed(vault: &mut Vault, pin: &WorkloadPin, cutoff_ms: Option<u64>) -> Id {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, pin, world());
    let order = PlaceArgs {
        workload,
        request: None,
        cutoff_ms,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    };
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order, world());
    outcome.order
}

fn passes(vault: &mut Vault, n: usize) {
    for _ in 0..n {
        vault.tick_after(PASS);
    }
}

fn read(vault: &mut Vault, order: Id) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, world())
}

fn attempt(vault: &mut Vault, order: Id) -> AttemptRow {
    let mut attempts = read(vault, order).attempts;
    assert_eq!(attempts.len(), 1, "{attempts:?}");
    attempts.remove(0).1
}

/// The job's record of its stop.
fn record(vault: &mut Vault, order: Id) -> CancelSeen {
    let seen = read(vault, order);
    seen.cancelled.expect("a stop was asked for")
}

/// A job whose attempt one runs, and the key of its unit.
fn running(vault: &mut Vault, pin: &WorkloadPin, cutoff_ms: Option<u64>) -> (Id, Id) {
    let order = placed(vault, pin, cutoff_ms);
    passes(vault, 3);
    let attempt = attempt(vault, order);
    assert_eq!(attempt.phase, AttemptPhase::Running, "{attempt:?}");
    (order, attempt.key)
}

fn request(order: Id, kind: Option<StopKind>) -> CancelRequest {
    CancelRequest {
        order,
        why: words::STOPPED,
        key: None,
        kind,
    }
}

fn ask(vault: &mut Vault, order: Id, kind: StopKind) -> OrderOutcome {
    vault.owner(verbs::ORDER_CANCEL, &request(order, Some(kind)), world())
}

/// The order closed as cancelled, on an end the scope told.
fn closed(vault: &mut Vault, order: Id) -> OrderSeen {
    let seen = read(vault, order);
    assert_eq!(seen.state.state, OrderState::Cancelled, "{seen:?}");
    let ended = seen.attempts.last().expect("an attempt").1.clone();
    assert_eq!(ended.phase, AttemptPhase::Ended);
    seen
}

// ---- 1 ----

/// The workload is told to write a checkpoint, once. No stop goes out before the checkpoint is complete, and the stop
/// does not wait for the rest of the grace after it. The record names the kind and the checkpoint, and a new order
/// that is handed that checkpoint starts from it.
#[test]
fn a_graceful_stop_waits_for_the_checkpoint_and_the_job_resumes_from_it() {
    let scope = Scope::new(POLITE);
    let mut vault = opened(&scope);
    let (order, key) = running(&mut vault, &workload(true, LONG, &[]), None);
    ask(&mut vault, order, StopKind::Graceful);
    let asked = record(&mut vault, order);
    assert_eq!((asked.kind, asked.ended_by), (StopKind::Graceful, None));
    assert_eq!((asked.checkpoint_asked_at, asked.checkpoint), (None, None));

    // The next pass tells the workload. It runs on, and nothing is put to its unit.
    passes(&mut vault, 1);
    let [(told_at, Signal::Checkpoint(_))] = scope.signals(key)[..] else {
        panic!("one checkpoint signal: {:?}", scope.signals(key))
    };
    let waiting = record(&mut vault, order);
    assert_eq!(waiting.checkpoint_asked_at, Some(Moment(told_at)));
    passes(&mut vault, 1);
    assert_eq!(scope.stops(key), vec![], "the checkpoint is not complete");
    assert_eq!(attempt(&mut vault, order).phase, AttemptPhase::Running);

    // The checkpoint is complete 40 s after the signal: the pass that sees it stops the unit, long before the grace.
    passes(&mut vault, 1);
    let [(stopped_at, None)] = scope.stops(key)[..] else {
        panic!("one graceful stop: {:?}", scope.stops(key))
    };
    assert!(stopped_at > told_at + 40_000 && stopped_at < told_at + LONG);
    passes(&mut vault, 2);
    let seen = closed(&mut vault, order);
    assert_eq!(scope.signals(key).len(), 1, "it was told once");
    assert_eq!(scope.stops(key).len(), 1, "it was stopped once");
    let record = seen.cancelled.expect("a stop was asked for");
    assert_eq!(record.ended_by, Some(StopKind::Graceful));
    let checkpoint = record.checkpoint.expect("one is recorded");
    assert_eq!(checkpoint.at, Moment(told_at + 40_000));
    assert!(checkpoint.at > record.at, "it is newer than the request");

    // The resume: whoever orders the job again reads the checkpoint off the record and hands it to the workload.
    let from = ["--resume-from".to_string(), checkpoint.digest.to_hex()];
    let (_, resumed) = running(&mut vault, &workload(true, LONG, &from), None);
    assert_ne!(resumed, key, "a new unit under a new key");
    let (started_with, kept) = (
        scope.unit(resumed, |unit| unit.args.clone()),
        scope.unit(key, |unit| unit.checkpoint.expect("it was written")),
    );
    assert_eq!(started_with, from);
    assert_eq!(kept, checkpoint, "it is the one the stopped job wrote");
}

// ---- 2 ----

/// A job that writes no checkpoint and ignores the stop: the stop follows once its grace has passed, the kill once
/// the grace has passed again. Until the unit is empty the attempt has no end, and its device is nobody else's.
#[test]
fn a_job_that_ignores_the_stop_is_killed_once_its_grace_has_passed() {
    let grace = 40_000;
    let scope = Scope::new(DEAF);
    let mut vault = opened(&scope);
    let (order, key) = running(&mut vault, &workload(true, grace, &[]), None);
    let next = placed(&mut vault, &workload(false, grace, &[]), None);
    ask(&mut vault, order, StopKind::Graceful);
    passes(&mut vault, 2);
    let (told_at, _) = scope.signals(key)[0];
    assert_eq!(scope.stops(key), vec![], "31 s of its 40 s have passed");
    passes(&mut vault, 1);
    let [(stopped_at, None)] = scope.stops(key)[..] else {
        panic!("one graceful stop: {:?}", scope.stops(key))
    };
    assert!(stopped_at >= told_at + grace);
    let held = |vault: &mut Vault| {
        let stopping = attempt(vault, order);
        assert_eq!(
            (stopping.phase, stopping.end),
            (AttemptPhase::Stopping, None)
        );
        assert_eq!(record(vault, order).ended_by, None, "nothing has ended yet");
        assert_eq!(read(vault, next).placements, vec![], "the device is held");
    };
    held(&mut vault);
    passes(&mut vault, 1);
    assert_eq!(
        scope.unit(key, |unit| unit.killed),
        None,
        "not before the grace"
    );
    held(&mut vault);
    passes(&mut vault, 2);
    let killed_at = scope.unit(key, |unit| unit.killed);
    assert_eq!(killed_at, Some(stopped_at + grace));
    let record = closed(&mut vault, order).cancelled.expect("a stop");
    assert_eq!(record.ended_by, Some(StopKind::Graceful));
    assert_eq!(
        record.checkpoint, None,
        "none was written after the request"
    );
    assert_eq!(scope.signals(key).len(), 1);
    passes(&mut vault, 2);
    let (_, placement) = read(&mut vault, next).placements.remove(0);
    assert_eq!(
        placement.devices,
        vec!["gpu0".to_string()],
        "now it is free"
    );
}

/// A stop the backend refuses is asked again at every pass, of either kind; a stop it took ends nothing while the
/// unit is not empty, and is shown as a stop under way also when its answer could not tell. All that time the attempt is
/// open and its device held.
#[test]
fn a_stop_that_fails_stays_open_and_is_asked_again_until_the_unit_is_empty() {
    for kind in [StopKind::Graceful, StopKind::Force] {
        let scope = Scope::new(POLITE);
        let mut vault = opened(&scope);
        let (order, key) = running(&mut vault, &workload(false, LONG, &[]), None);
        let next = placed(&mut vault, &workload(false, LONG, &[]), None);
        scope.with(|bench| {
            (bench.refuses_stops, bench.unit_stays, bench.unsure) = (true, true, true);
        });
        ask(&mut vault, order, kind);
        passes(&mut vault, 3);
        assert_eq!(scope.stops(key).len(), 3, "asked at every pass");
        let refused = attempt(&mut vault, order);
        assert_eq!((refused.phase, refused.end), (AttemptPhase::Running, None));
        assert_eq!(record(&mut vault, order).sent, None, "the scope took none");

        scope.with(|bench| bench.refuses_stops = false);
        passes(&mut vault, 3);
        let taken = attempt(&mut vault, order);
        assert_eq!((taken.phase, taken.end), (AttemptPhase::Stopping, None));
        let open = record(&mut vault, order);
        assert_eq!((open.sent, open.ended_by), (Some(kind), None));
        let state = read(&mut vault, order).state.state;
        assert_eq!(state, OrderState::Placed { n: 1 }, "the order is open");
        assert_eq!(read(&mut vault, next).placements, vec![]);

        scope.with(|bench| bench.unit_stays = false);
        passes(&mut vault, 2);
        let record = closed(&mut vault, order).cancelled.expect("a stop");
        assert_eq!(record.ended_by, Some(kind));
    }
}

// ---- 3 ----

/// The next pass kills the unit of a resumable job that ignores every request, with an hour of grace left and at the
/// very pass at which half its maximum is reached: no signal goes out before it.
#[test]
fn a_force_stop_kills_at_once_with_no_checkpoint_and_no_grace() {
    let scope = Scope::new(DEAF);
    let mut vault = opened(&scope);
    let maximum = 7 * PASS;
    let pin = workload(true, LONG, &[]);
    let (order, key) = running(&mut vault, &pin, Some(maximum));
    let started = attempt(&mut vault, order).started_at.0;
    while vault.now() + PASS < started + maximum / 2 {
        passes(&mut vault, 1);
    }
    assert_eq!(
        scope.signals(key),
        vec![],
        "half the maximum is not reached"
    );
    ask(&mut vault, order, StopKind::Force);
    let asked_at = record(&mut vault, order).at.0;
    passes(&mut vault, 1);
    assert!(vault.now() >= started + maximum / 2, "now it is");
    let [(killed_at, Some(StopKind::Force))] = scope.stops(key)[..] else {
        panic!("one force stop: {:?}", scope.stops(key))
    };
    assert!(killed_at < asked_at + 2 * PASS);
    let unit = |unit: &Unit| (unit.told_to_end, unit.killed, unit.empty);
    let at_once = (None, Some(killed_at), Some(killed_at));
    assert_eq!(scope.unit(key, unit), at_once, "killed, not told to end");
    passes(&mut vault, 2);
    let record = closed(&mut vault, order).cancelled.expect("a stop");
    assert_eq!(scope.signals(key), vec![], "no checkpoint was asked for");
    assert_eq!(record.kind, StopKind::Force);
    assert_eq!(record.ended_by, Some(StopKind::Force));
    assert_eq!(
        (record.checkpoint_asked_at, record.checkpoint),
        (None, None)
    );
}

// ---- 4 ----

/// A force ends a graceful stop at once, while the job writes its checkpoint and while its unit was told to end. What
/// is asked after it changes nothing, and a request asked twice is one request.
#[test]
fn a_force_overtakes_a_graceful_stop_and_nothing_takes_it_back() {
    for resumable in [true, false] {
        let scope = Scope::new(DEAF);
        let mut vault = opened(&scope);
        let (order, key) = running(&mut vault, &workload(resumable, LONG, &[]), None);
        let first = ask(&mut vault, order, StopKind::Graceful);
        let asked = record(&mut vault, order);
        assert_eq!(ask(&mut vault, order, StopKind::Graceful), first);
        assert_eq!(record(&mut vault, order), asked, "asked twice, asked once");
        passes(&mut vault, 2);
        // The graceful stop is under way: the resumable job was told to write, the other one to end.
        let under_way = (scope.signals(key).len(), scope.stops(key).len());
        assert_eq!(under_way, if resumable { (1, 0) } else { (0, 1) });
        assert_eq!(scope.unit(key, |unit| unit.empty), None);

        ask(&mut vault, order, StopKind::Force);
        let forced = record(&mut vault, order);
        assert_eq!((forced.kind, forced.at), (StopKind::Force, asked.at));
        for kind in [StopKind::Graceful, StopKind::Force, StopKind::Graceful] {
            ask(&mut vault, order, kind);
            assert_eq!(
                record(&mut vault, order),
                forced,
                "{kind:?} changes nothing"
            );
        }
        let forced_at = vault.now();
        passes(&mut vault, 1);
        let (killed_at, kind) = *scope.stops(key).last().expect("a stop");
        assert_eq!(kind, Some(StopKind::Force));
        assert!(killed_at <= forced_at + PASS, "at the next pass");
        assert_eq!(scope.unit(key, |unit| unit.empty), Some(killed_at));
        passes(&mut vault, 2);
        let seen = closed(&mut vault, order);
        let record = seen.cancelled.expect("a stop");
        assert_eq!(record.ended_by, Some(StopKind::Force));
        assert_eq!(record.checkpoint, None);
        let forces = scope
            .stops(key)
            .into_iter()
            .filter(|(_, kind)| kind.is_some());
        assert_eq!(forces.count(), 1, "the unit was killed once");
        assert_eq!(
            scope.signals(key).len(),
            under_way.0,
            "and told nothing more"
        );
    }
}

/// A checkpoint the job completed before the force came stands in the record: a resume starts from it.
#[test]
fn a_checkpoint_written_before_the_force_is_kept_in_the_record() {
    let scope = Scope::new(Manner {
        writes_in: Some(10_000),
        ends_when_told: false,
    });
    let mut vault = opened(&scope);
    let (order, key) = running(&mut vault, &workload(true, LONG, &[]), None);
    ask(&mut vault, order, StopKind::Graceful);
    passes(&mut vault, 2);
    assert_eq!(scope.stops(key).len(), 1, "the checkpoint was complete");
    ask(&mut vault, order, StopKind::Force);
    passes(&mut vault, 3);
    let record = closed(&mut vault, order).cancelled.expect("a stop");
    assert_eq!(record.ended_by, Some(StopKind::Force));
    let kept = scope.unit(key, |unit| unit.checkpoint);
    assert!(kept.is_some());
    assert_eq!(record.checkpoint, kept);
}

// ---- 5 ----

/// What the scope was asked for one job, its moments counted from the request, and the record at the end.
type Course = (Vec<(u64, Signal)>, Vec<(u64, Vec<u8>)>, CancelSeen);

/// One job stopped by `stop`, a request in whatever bytes, over a scope of today or of before the kinds.
fn course<T: Serialize>(resumable: bool, old: bool, stop: impl Fn(Id) -> T) -> Course {
    let scope = Scope::new(DEAF);
    scope.with(|bench| bench.old = old);
    let mut vault = opened(&scope);
    let (order, key) = running(&mut vault, &workload(resumable, 40_000, &[]), None);
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &stop(order), world());
    passes(&mut vault, 7);
    let mut record = closed(&mut vault, order).cancelled.expect("a stop");
    let from = record.at.0;
    let since = |at: u64| at - from;
    let told = record.checkpoint_asked_at.map(|at| Moment(since(at.0)));
    (record.at, record.checkpoint_asked_at) = (Moment(0), told);
    scope.unit(key, |unit| {
        let signals = unit
            .signals
            .iter()
            .map(|(at, signal)| (since(*at), *signal));
        // The key of an attempt is another in each vault: what is compared is all that follows it.
        let head = enc(&ScopeKey { key }).len();
        let stops = unit
            .stops
            .iter()
            .map(|(at, bytes)| (since(*at), bytes[head..].to_vec()));
        (signals.collect(), stops.collect(), record)
    })
}

/// The old request, the new one with no kind and the one that says `graceful` run the same course, for a resumable job
/// and for another. The scope is asked in the bytes of before the kinds, so a scope that knows none serves on.
#[test]
fn a_request_that_names_no_kind_is_a_graceful_stop() {
    let before = |order| CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    for resumable in [true, false] {
        let old_frame = course(resumable, false, before);
        assert_eq!(old_frame.0.len(), usize::from(resumable), "{old_frame:?}");
        assert_eq!(old_frame.2.kind, StopKind::Graceful);
        assert_eq!(old_frame.2.ended_by, Some(StopKind::Graceful));
        assert!(!old_frame.1.is_empty());
        assert!(old_frame.1.iter().all(|(_, tail)| tail.is_empty()));
        let unnamed = course(resumable, false, |order| request(order, None));
        assert_eq!(unnamed, old_frame);
        let graceful = Some(StopKind::Graceful);
        let named = course(resumable, false, |order| request(order, graceful));
        assert_eq!(named, old_frame);
        let old_scope = course(resumable, true, before);
        assert_eq!(old_scope, old_frame, "over a scope of before the kinds");
    }
}

/// The bytes: with no kind they are those of before, by id and by the caller's key; a kind stands at the end; a kind
/// this pack does not know is refused, and nothing is stopped on it. A stored row of before reads as graceful.
#[test]
fn the_old_bytes_still_read_and_an_unknown_kind_is_not_taken_for_a_graceful_one() {
    let order = id("an order");
    for key in [None, Some(b"run-0001".to_vec())] {
        let args = CancelArgs {
            order,
            why: words::STOPPED,
            key: key.clone(),
        };
        let unnamed = CancelRequest {
            key: key.clone(),
            ..request(order, None)
        };
        assert_eq!(enc(&unnamed), enc(&args));
        assert_eq!(postcard::from_bytes(&enc(&args)), Ok(unnamed.clone()));
        for (kind, byte) in [(StopKind::Graceful, 0), (StopKind::Force, 1)] {
            let named = CancelRequest {
                kind: Some(kind),
                ..unnamed.clone()
            };
            let tail = [enc(&(order, words::STOPPED, &key)), vec![1, byte]].concat();
            assert_eq!(enc(&named), tail);
            assert_eq!(postcard::from_bytes(&tail), Ok(named));
        }
    }
    let bare = ScopeStop {
        key: order,
        kind: None,
    };
    assert_eq!(enc(&bare), enc(&ScopeKey { key: order }));
    assert_eq!(
        postcard::from_bytes(&enc(&ScopeKey { key: order })),
        Ok(bare)
    );

    // A stored row is taken only when its bytes are the ones its form writes: the row of before still is.
    #[derive(Serialize)]
    struct RowOfBefore {
        why: Name,
        at: Moment,
    }
    let stored = stored_form::encode(&RowOfBefore {
        why: words::STOPPED,
        at: Moment(9),
    });
    let row: CancelRow = stored_form::decode(&stored.expect("a stored form")).expect("it reads");
    assert_eq!((row.at, row.kind), (Moment(9), StopKind::Graceful));
    assert_eq!((row.sent, row.ended_by, row.checkpoint), (None, None, None));

    let scope = Scope::new(POLITE);
    let mut vault = opened(&scope);
    let (order, key) = running(&mut vault, &workload(false, LONG, &[]), None);
    let unknown = (order, words::STOPPED, None::<Vec<u8>>, Some(2u8));
    let refusal = refused(vault.owner_answer(verbs::ORDER_CANCEL, &unknown, world()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    passes(&mut vault, 1);
    assert_eq!(read(&mut vault, order).cancelled, None);
    assert_eq!(scope.stops(key), vec![]);
}

/// A member may stop a job by the power the pack's own preset gives the role, and asks for either kind by it, with no ask
/// before it. Who has no Grant is refused both kinds with the word that refuses the old request.
#[test]
fn either_kind_is_asked_with_the_power_to_cancel_and_with_no_other() {
    for kind in [None, Some(StopKind::Graceful), Some(StopKind::Force)] {
        let scope = Scope::new(POLITE);
        let mut vault = opened(&scope);
        let (order, _) = running(&mut vault, &workload(false, LONG, &[]), None);
        let member = vault.let_in("Bea", Some(world()));
        let nobody = vault.let_in("Cem", None);
        let stop = request(order, kind);
        let by_nobody = vault.call_as(&nobody.key, verbs::ORDER_CANCEL, &stop, world());
        assert_eq!(refused(by_nobody).word, Name::new("grant.missing_power"));
        assert_eq!(read(&mut vault, order).cancelled, None);
        let asks = vault.open_asks().len();
        let by_member = vault.call_as(&member.key, verbs::ORDER_CANCEL, &stop, world());
        done(by_member, &verbs::ORDER_CANCEL);
        assert_eq!(vault.open_asks().len(), asks, "nobody else is asked");
        passes(&mut vault, 3);
        let record = closed(&mut vault, order).cancelled.expect("a stop");
        assert_eq!(record.ended_by, Some(kind.unwrap_or_default()));
    }
}
