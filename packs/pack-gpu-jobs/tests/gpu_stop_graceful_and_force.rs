//! Cancellation through the Gate. A fake Linux scope runs on the same clock as the vault.
mod laboratory;
use StopKind::{Force, Graceful};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::form as stored_form;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use core_pack_api::{ActContext, ContentHash};
use laboratory::{
    Backend, bytes as enc, card, facts, id, named, order, passes, pin, seen as read, serving, world,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::stop::{Due, asked, due, due_untold, ended_by, heard};
use pack_gpu_jobs::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use proptest::prelude::*;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

const UNIT_FORM: Name = Name::new("linux-scope.form.unit");
const PASS: u64 = 31_000;
const LONG: u64 = 3_600_000;

#[derive(Clone, Copy, Default)]
struct Manner {
    writes_in: Option<u64>,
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

#[derive(Clone, Default)]
struct Unit {
    args: Vec<String>,
    grace_ms: u64,
    cutoff_at: Option<Moment>,
    signals: Vec<(u64, Signal)>,
    // Include refused stops. The scope checks the wire bytes at receipt.
    stops: Vec<(u64, Option<StopKind>)>,
    told: ScopeTold,
    told_to_end: Option<u64>,
    killed: Option<u64>,
    empty: Option<u64>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Delivery {
    #[default]
    Immediate,
    Refused,
    Pending,
    Unknown,
}
#[derive(Default)]
struct Bench {
    manner: Manner,
    delivery: Delivery,
    // Legacy scopes accept a bare key and return only the state.
    old: bool,
    units: BTreeMap<Id, Unit>,
}

#[derive(Clone)]
struct Scope(Arc<Mutex<Bench>>);

impl Unit {
    fn run_to(&mut self, now: u64, manner: Manner, stays: bool) {
        let wrote_at = self.signals.iter().find_map(|(at, signal)| {
            matches!(signal, Signal::Checkpoint(_)).then_some(at + manner.writes_in?)
        });
        if let Some(at) = wrote_at
            && at <= now
            && self.killed.is_none_or(|killed| at <= killed)
            && self.empty.is_none_or(|empty| at <= empty)
        {
            self.told.checkpoint = Some(checkpoint(at));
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
        match (self.empty, self.told.stop) {
            (Some(_), _) => ScopeState::Ended {
                end: End {
                    cause: words::STOPPED,
                    occupied_ms: 1_000,
                    exit: None,
                    checkpoint: self.told.checkpoint.map(|seen| seen.digest),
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
    fn bench(&self) -> MutexGuard<'_, Bench> {
        self.0.lock().unwrap()
    }

    fn unit(&self, key: Id) -> Unit {
        self.bench().units[&key].clone()
    }
}

type UnitSpec = (String, ContentHash, Vec<(String, ContentHash)>, u32, u64);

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
            scopes: vec![UNIT_FORM],
            devices: vec![card("gpu0", live.first().map(|unit| unit.key))],
            running: live,
            ..facts(id("machine"))
        }
    }

    fn launch(&mut self, ask: ScopeLaunch) -> ScopeState {
        let (_, _, _, _, grace_ms): UnitSpec = decode(&ask.spec);
        let unit = self.units.entry(ask.key).or_insert(Unit {
            args: ask.args,
            grace_ms,
            cutoff_at: ask.cutoff_at,
            ..Unit::default()
        });
        unit.state()
    }

    fn stop(&mut self, now: u64, bytes: &[u8]) -> Result<ScopeState, Refusal> {
        let ScopeStop { key, kind } = if self.old {
            let ScopeKey { key } = decode(bytes);
            ScopeStop { key, kind: None }
        } else {
            decode(bytes)
        };
        let bare = enc(&ScopeKey { key });
        let expected = match kind {
            None => bare,
            Some(Force) => [bare, vec![1, 1]].concat(),
            Some(Graceful) => panic!("a graceful stop must use the legacy bare key"),
        };
        assert_eq!(bytes, expected);
        let unit = self.units.get_mut(&key).expect("a launched unit");
        unit.stops.push((now, kind));
        if self.delivery == Delivery::Refused {
            return Err(Refusal::new(words::NO_SCOPE, "no stop reaches the unit"));
        }
        let kind = kind.unwrap_or_default();
        unit.told.stop = unit.told.stop.max(Some(kind));
        match kind {
            Graceful => unit.told_to_end = unit.told_to_end.or(Some(now)),
            Force => unit.killed = unit.killed.or(Some(now)),
        }
        unit.run_to(now, self.manner, self.delivery == Delivery::Pending);
        Ok(if self.delivery == Delivery::Immediate {
            unit.state()
        } else {
            ScopeState::CannotTell
        })
    }
}

impl Backend for Scope {
    fn answer(&self, op: &str, cx: &ActContext, args: &[u8]) -> Result<Vec<u8>, Refusal> {
        let now = cx.at.0;
        let mut bench = self.bench();
        let (manner, stays) = (bench.manner, bench.delivery == Delivery::Pending);
        for unit in bench.units.values_mut() {
            unit.run_to(now, manner, stays);
        }
        let key_of = |bytes: &[u8]| decode::<ScopeKey>(bytes).key;
        Ok(match op {
            "describe" => enc(&bench.describe()),
            "launch" => enc(&bench.launch(decode(args))),
            "stop" => enc(&bench.stop(now, args)?),
            "signal" => {
                let ask: ScopeSignal = decode(args);
                let unit = bench.units.get_mut(&ask.key).expect("a launched unit");
                unit.signals.push((now, ask.signal));
                enc(&unit.state())
            }
            "look_up" => match bench.units.get(&key_of(args)) {
                None => enc(&ScopeState::NotKnown),
                Some(unit) if bench.old => enc(&unit.state()),
                Some(unit) => enc(&ScopeSeen {
                    state: unit.state(),
                    told: Some(unit.told),
                }),
            },
            "forget" => enc(&ScopeState::NotKnown),
            "output" => Vec::new(),
            _ => panic!("unexpected operation {op}"),
        })
    }
}

fn opened(manner: Manner, old: bool) -> (Scope, Vault) {
    let scope = Scope(Arc::new(Mutex::new(Bench {
        manner,
        old,
        ..Bench::default()
    })));
    let ops = [
        "describe", "look_up", "output", "launch", "stop", "signal", "forget",
    ];
    let (bench, bench_body) = named(laboratory::STAND_IN, scope.clone(), &ops, &[]);
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(bench.clone(), bench_body);
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&bench);
    serving(&mut vault);
    (scope, vault)
}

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
            devices: vec![laboratory::exclusive_gpu(16_000)],
            ..Request::default()
        },
        resumable,
        ..pin("train")
    }
}

fn placed(vault: &mut Vault, pin: &WorkloadPin, cutoff_ms: Option<u64>) -> Id {
    order(vault, pin, world(), |o| o.cutoff_ms = cutoff_ms)
}

fn attempt(vault: &mut Vault, order: Id) -> AttemptRow {
    let mut attempts = read(vault, order).attempts;
    assert_eq!(attempts.len(), 1, "{attempts:?}");
    attempts.remove(0).1
}

fn record(vault: &mut Vault, order: Id) -> CancelSeen {
    read(vault, order).cancelled.expect("a stop was asked for")
}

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

fn closed(vault: &mut Vault, order: Id, expected: StopKind) -> CancelSeen {
    let seen = read(vault, order);
    assert_eq!(seen.state.state, OrderState::Cancelled, "{seen:?}");
    assert_eq!(seen.attempts.last().unwrap().1.phase, AttemptPhase::Ended);
    let record = seen.cancelled.unwrap();
    assert_eq!((record.kind, record.ended_by), (expected, Some(expected)));
    record
}

fn start(
    manner: Manner,
    resumable: bool,
    grace: u64,
    cutoff: Option<u64>,
) -> (Scope, Vault, Id, Id) {
    let (scope, mut vault) = opened(manner, false);
    let (order, key) = running(&mut vault, &workload(resumable, grace, &[]), cutoff);
    (scope, vault, order, key)
}

#[test]
fn a_graceful_stop_waits_for_the_checkpoint_and_the_job_resumes_from_it() {
    let (scope, mut vault, order, key) = start(POLITE, true, LONG, None);
    ask(&mut vault, order, Graceful);
    let asked = record(&mut vault, order);
    assert_eq!((asked.kind, asked.ended_by), (Graceful, None));
    assert_eq!((asked.checkpoint_asked_at, asked.checkpoint), (None, None));

    passes(&mut vault, 1);
    let [(told_at, Signal::Checkpoint(_))] = scope.unit(key).signals[..] else {
        panic!("one checkpoint signal: {:?}", scope.unit(key).signals)
    };
    let waiting = record(&mut vault, order);
    assert_eq!(waiting.checkpoint_asked_at, Some(Moment(told_at)));
    passes(&mut vault, 1);
    assert_eq!(
        scope.unit(key).stops,
        vec![],
        "the checkpoint is not complete"
    );
    assert_eq!(attempt(&mut vault, order).phase, AttemptPhase::Running);

    passes(&mut vault, 1);
    let [(stopped_at, None)] = scope.unit(key).stops[..] else {
        panic!("one graceful stop: {:?}", scope.unit(key).stops)
    };
    assert!(stopped_at > told_at + 40_000 && stopped_at < told_at + LONG);
    passes(&mut vault, 2);
    let record = closed(&mut vault, order, Graceful);
    assert_eq!(scope.unit(key).signals.len(), 1, "it was told once");
    assert_eq!(scope.unit(key).stops.len(), 1, "it was stopped once");
    let checkpoint = record.checkpoint.expect("one is recorded");
    assert_eq!(checkpoint.at, Moment(told_at + 40_000));
    assert!(checkpoint.at > record.at, "it is newer than the request");

    let from = ["--resume-from".to_string(), checkpoint.digest.to_hex()];
    let (_, resumed) = running(&mut vault, &workload(true, LONG, &from), None);
    assert_ne!(resumed, key, "a new unit under a new key");
    assert_eq!(scope.unit(resumed).args, from);
    let kept = scope.unit(key).told.checkpoint.unwrap();
    assert_eq!(kept, checkpoint, "it is the one the stopped job wrote");
}

#[test]
fn a_job_that_ignores_the_stop_is_killed_once_its_grace_has_passed() {
    let grace = 40_000;
    let (scope, mut vault, order, key) = start(DEAF, true, grace, None);
    let next = placed(&mut vault, &workload(false, grace, &[]), None);
    ask(&mut vault, order, Graceful);
    passes(&mut vault, 2);
    let (told_at, _) = scope.unit(key).signals[0];
    assert_eq!(
        scope.unit(key).stops,
        vec![],
        "31 s of its 40 s have passed"
    );
    passes(&mut vault, 1);
    let [(stopped_at, None)] = scope.unit(key).stops[..] else {
        panic!("one graceful stop: {:?}", scope.unit(key).stops)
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
    assert_eq!(scope.unit(key).killed, None, "not before the grace");
    held(&mut vault);
    passes(&mut vault, 2);
    let killed_at = scope.unit(key).killed;
    assert_eq!(killed_at, Some(stopped_at + grace));
    let record = closed(&mut vault, order, Graceful);
    assert_eq!(
        record.checkpoint, None,
        "none was written after the request"
    );
    assert_eq!(scope.unit(key).signals.len(), 1);
    passes(&mut vault, 2);
    let (_, placement) = read(&mut vault, next).placements.remove(0);
    assert_eq!(
        placement.devices,
        vec!["gpu0".to_string()],
        "now it is free"
    );
}

#[test]
fn a_stop_that_fails_stays_open_and_is_asked_again_until_the_unit_is_empty() {
    for kind in [Graceful, Force] {
        let (scope, mut vault, order, key) = start(POLITE, false, LONG, None);
        let next = placed(&mut vault, &workload(false, LONG, &[]), None);
        scope.bench().delivery = Delivery::Refused;
        ask(&mut vault, order, kind);
        passes(&mut vault, 3);
        assert_eq!(scope.unit(key).stops.len(), 3, "asked at every pass");
        let refused = attempt(&mut vault, order);
        assert_eq!((refused.phase, refused.end), (AttemptPhase::Running, None));
        assert_eq!(record(&mut vault, order).sent, None, "the scope took none");

        scope.bench().delivery = Delivery::Pending;
        passes(&mut vault, 3);
        let taken = attempt(&mut vault, order);
        assert_eq!((taken.phase, taken.end), (AttemptPhase::Stopping, None));
        let open = record(&mut vault, order);
        assert_eq!((open.sent, open.ended_by), (Some(kind), None));
        let state = read(&mut vault, order).state.state;
        assert_eq!(state, OrderState::Placed { n: 1 }, "the order is open");
        assert_eq!(read(&mut vault, next).placements, vec![]);

        scope.bench().delivery = Delivery::Unknown;
        passes(&mut vault, 2);
        closed(&mut vault, order, kind);
    }
}

#[test]
fn a_force_stop_kills_at_once_with_no_checkpoint_and_no_grace() {
    let maximum = 7 * PASS;
    let (scope, mut vault, order, key) = start(DEAF, true, LONG, Some(maximum));
    let started = attempt(&mut vault, order).started_at.0;
    while vault.now() + PASS < started + maximum / 2 {
        passes(&mut vault, 1);
    }
    assert_eq!(
        scope.unit(key).signals,
        vec![],
        "half the maximum is not reached"
    );
    ask(&mut vault, order, Force);
    let asked_at = record(&mut vault, order).at.0;
    passes(&mut vault, 1);
    assert!(vault.now() >= started + maximum / 2, "now it is");
    let [(killed_at, Some(Force))] = scope.unit(key).stops[..] else {
        panic!("one force stop: {:?}", scope.unit(key).stops)
    };
    assert!(killed_at < asked_at + 2 * PASS);
    let unit = scope.unit(key);
    assert_eq!(unit.told_to_end, None);
    assert_eq!(
        (unit.killed, unit.empty),
        (Some(killed_at), Some(killed_at))
    );
    passes(&mut vault, 2);
    let record = closed(&mut vault, order, Force);
    assert_eq!(
        scope.unit(key).signals,
        vec![],
        "no checkpoint was asked for"
    );
    assert_eq!(
        (record.checkpoint_asked_at, record.checkpoint),
        (None, None)
    );
}

#[test]
fn a_force_overtakes_a_graceful_stop_and_nothing_takes_it_back() {
    for resumable in [true, false] {
        let (scope, mut vault, order, key) = start(DEAF, resumable, LONG, None);
        let first = ask(&mut vault, order, Graceful);
        let asked = record(&mut vault, order);
        assert_eq!(ask(&mut vault, order, Graceful), first);
        assert_eq!(record(&mut vault, order), asked, "asked twice, asked once");
        passes(&mut vault, 2);
        let under_way = (scope.unit(key).signals.len(), scope.unit(key).stops.len());
        assert_eq!(under_way, if resumable { (1, 0) } else { (0, 1) });
        assert_eq!(scope.unit(key).empty, None);

        ask(&mut vault, order, Force);
        let forced = record(&mut vault, order);
        assert_eq!((forced.kind, forced.at), (Force, asked.at));
        for kind in [Graceful, Force, Graceful] {
            ask(&mut vault, order, kind);
            assert_eq!(
                record(&mut vault, order),
                forced,
                "{kind:?} changes nothing"
            );
        }
        let forced_at = vault.now();
        passes(&mut vault, 1);
        let (killed_at, kind) = *scope.unit(key).stops.last().expect("a stop");
        assert_eq!(kind, Some(Force));
        assert!(killed_at <= forced_at + PASS, "at the next pass");
        assert_eq!(scope.unit(key).empty, Some(killed_at));
        passes(&mut vault, 2);
        let record = closed(&mut vault, order, Force);
        assert_eq!(record.checkpoint, None);
        let forces = scope
            .unit(key)
            .stops
            .into_iter()
            .filter(|(_, kind)| *kind == Some(Force));
        assert_eq!(forces.count(), 1, "the unit was killed once");
        assert_eq!(
            scope.unit(key).signals.len(),
            under_way.0,
            "and told nothing more"
        );
    }
}

#[test]
fn a_checkpoint_written_before_the_force_is_kept_in_the_record() {
    let writes = Manner {
        writes_in: Some(10_000),
        ends_when_told: false,
    };
    let (scope, mut vault, order, key) = start(writes, true, LONG, None);
    ask(&mut vault, order, Graceful);
    passes(&mut vault, 2);
    assert_eq!(
        scope.unit(key).stops.len(),
        1,
        "the checkpoint was complete"
    );
    ask(&mut vault, order, Force);
    passes(&mut vault, 3);
    let record = closed(&mut vault, order, Force);
    let kept = scope.unit(key).told.checkpoint;
    assert!(kept.is_some());
    assert_eq!(record.checkpoint, kept);
}

type Course = (Vec<(u64, Signal)>, Vec<(u64, Option<StopKind>)>, CancelSeen);

fn course<T: Serialize>(resumable: bool, old: bool, stop: impl Fn(Id) -> T) -> Course {
    let (scope, mut vault) = opened(DEAF, old);
    let (order, key) = running(&mut vault, &workload(resumable, 40_000, &[]), None);
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &stop(order), world());
    passes(&mut vault, 7);
    let mut record = closed(&mut vault, order, Graceful);
    // Different vaults assign different keys and start at different times.
    let mut unit = scope.unit(key);
    let from = record.at.0;
    record.at = Moment(0);
    record.checkpoint_asked_at = record.checkpoint_asked_at.map(|at| Moment(at.0 - from));
    for (at, _) in &mut unit.signals {
        *at -= from;
    }
    for (at, _) in &mut unit.stops {
        *at -= from;
    }
    (unit.signals, unit.stops, record)
}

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
        assert!(!old_frame.1.is_empty());
        assert!(old_frame.1.iter().all(|(_, kind)| kind.is_none()));
        for kind in [None, Some(Graceful)] {
            assert_eq!(
                course(resumable, false, |order| request(order, kind)),
                old_frame
            );
        }
        assert_eq!(course(resumable, true, before), old_frame);
    }
}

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
        for (kind, byte) in [(Graceful, 0), (Force, 1)] {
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
    let legacy = enc(&ScopeKey { key: order });
    assert_eq!(enc(&bare), legacy);
    assert_eq!(postcard::from_bytes(&legacy), Ok(bare));

    // A stored form must reproduce the legacy bytes when decoded and re-encoded.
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
    assert_eq!((row.at, row.kind), (Moment(9), Graceful));
    assert_eq!((row.sent, row.ended_by, row.checkpoint), (None, None, None));

    let (scope, mut vault, order, key) = start(POLITE, false, LONG, None);
    let unknown = (order, words::STOPPED, None::<Vec<u8>>, Some(2u8));
    let refusal = refused(vault.owner_answer(verbs::ORDER_CANCEL, &unknown, world()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    passes(&mut vault, 1);
    assert_eq!(read(&mut vault, order).cancelled, None);
    assert_eq!(scope.unit(key).stops, vec![]);
}

#[test]
fn either_kind_is_asked_with_the_power_to_cancel_and_with_no_other() {
    for kind in [None, Some(Graceful), Some(Force)] {
        let (_, mut vault, order, _) = start(POLITE, false, LONG, None);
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
        closed(&mut vault, order, kind.unwrap_or_default());
    }
}

fn row(kind: StopKind, at: u64) -> CancelRow {
    asked(None, words::STOPPED, kind, Moment(at)).expect("a first request writes a row")
}

fn checkpoint(at: u64) -> CheckpointSeen {
    CheckpointSeen {
        digest: BlobHash::of(&at.to_be_bytes()),
        at: Moment(at),
    }
}

fn told(stop: Option<StopKind>, checkpoint_at: Option<u64>) -> ScopeTold {
    ScopeTold {
        stop,
        checkpoint: checkpoint_at.map(checkpoint),
    }
}

fn kinds() -> impl Strategy<Value = StopKind> {
    prop_oneof![Just(Graceful), Just(Force)]
}

#[test]
fn a_job_of_another_scope_form_is_told_and_then_stopped() {
    let pin = WorkloadPin {
        scope_form: Name::new("a.form"),
        ..workload(true, 500, &[])
    };
    let mut row = row(Graceful, 1_000);
    assert_eq!(due(&row, Some(&pin), Moment(1_000)), Due::Checkpoint);
    row.checkpoint_asked_at = Some(Moment(1_000));
    let next = due(&row, Some(&pin), Moment(1_001));
    assert_eq!(next, Due::Stop(Graceful));
}

#[test]
fn the_scope_says_which_stop_ended_the_job() {
    let sent = CancelRow {
        sent: Some(Force),
        ..row(Force, 1)
    };
    let of = |told: Option<ScopeTold>, cause| ended_by(&sent, told.as_ref(), &cause);
    let graceful = told(Some(Graceful), None);
    assert_eq!(of(Some(graceful), words::EXITED), Some(Graceful));
    assert_eq!(of(Some(told(None, None)), words::EXITED), None);
    assert_eq!(of(None, words::EXITED), Some(Force));
    let unsent = row(Force, 1);
    assert_eq!(ended_by(&unsent, None, &words::EXITED), None);
    assert_eq!(ended_by(&unsent, None, &words::STOPPED), Some(Force));
}

proptest! {
    #[test]
    fn the_strongest_request_is_in_force(asks in prop::collection::vec(kinds(), 1..12)) {
        let mut standing = None;
        let mut forced = false;
        for (n, kind) in asks.into_iter().enumerate() {
            let why = if n == 0 { words::STOPPED } else { words::CANCELLED };
            let next = asked(standing.as_ref(), why, kind, Moment(n as u64));
            prop_assert_eq!(next.is_some(), n == 0 || (kind == Force && !forced));
            forced |= kind == Force;
            standing = next.or(standing);
            let row = standing.as_ref().unwrap();
            let expected = if forced { Force } else { Graceful };
            prop_assert_eq!(row.kind, expected);
            prop_assert_eq!((&row.why, row.at), (&words::STOPPED, Moment(0)));
        }
    }

    #[test]
    fn a_stop_waits_for_a_checkpoint_only_when_it_may(
        kind in kinds(),
        resumable in any::<bool>(),
        grace_ms in 0..2_000u64,
        checkpoint_asked_after in prop::option::of(0..2_000u64),
        checkpoint_at in prop::option::of(0..4_000u64),
        stop in prop::option::of(kinds()),
        later in 0..6_000u64,
    ) {
        let at = 1_000;
        let pin = workload(resumable, grace_ms, &[]);
        let asked_at = checkpoint_asked_after.map(|after| Moment(at + after));
        let row = CancelRow { checkpoint_asked_at: asked_at, ..row(kind, at) };
        let row = heard(row, Some(&told(stop, checkpoint_at)));
        let now = Moment(at + later);
        let is = due(&row, Some(&pin), now);
        let newer = checkpoint_at.is_some_and(|done| done > at);
        prop_assert_eq!(row.checkpoint.is_some(), newer);
        let straight = kind == Force || !resumable || newer || stop.is_some();
        let expected = match asked_at {
            _ if straight => Due::Stop(kind),
            None => Due::Checkpoint,
            Some(told) if grace_ms == 0 || now.0 >= told.0 + grace_ms => Due::Stop(kind),
            Some(_) => Due::Wait,
        };
        prop_assert_eq!(is, expected);
        if is == Due::Checkpoint {
            // An undelivered signal gets the same deadline, measured from the request.
            let deadline = at + grace_ms;
            prop_assert_eq!(due_untold(&row, Some(&pin), Moment(deadline)), Due::Stop(kind));
            if grace_ms > 0 {
                prop_assert_eq!(due_untold(&row, Some(&pin), Moment(deadline - 1)), Due::Wait);
            }
        }
        if let Due::Stop(_) = is {
            let after = heard(row, Some(&told(None, None)));
            prop_assert_eq!(due(&after, Some(&pin), Moment(now.0 + later)), is);
        }
    }

    #[test]
    fn the_latest_checkpoint_after_the_request_is_kept(
        seen in prop::collection::vec(prop::option::of(0..100u64), 0..12),
    ) {
        let mut row = row(Graceful, 50);
        for at in &seen {
            row = heard(row, Some(&told(None, *at)));
        }
        let latest = seen.iter().flatten().copied().filter(|at| *at > 50).max();
        prop_assert_eq!(row.checkpoint.map(|seen| seen.at.0), latest);
    }
}
