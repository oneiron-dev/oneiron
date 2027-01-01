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
use std::sync::{Arc, Mutex};

const UNIT_FORM: Name = Name::new("linux-scope.form.unit");
const PASS: u64 = 31_000;
const LONG: u64 = 3_600_000;

#[derive(Default, Clone, Copy)]
enum Delivery {
    #[default]
    Accepted,
    Refused,
    Pending,
    Stopping,
}

#[derive(Clone)]
struct Unit {
    args: Vec<String>,
    grace_ms: u64,
    state: ScopeState,
    told: ScopeTold,
    signals: Vec<(u64, Signal)>,
    stops: Vec<(u64, Option<StopKind>)>,
}

impl Unit {
    fn finish(&mut self) {
        let mut end = laboratory::end(words::STOPPED, None, 1_000);
        end.checkpoint = self.told.checkpoint.map(|seen| seen.digest);
        self.state = ScopeState::Ended {
            end,
            outputs: vec![],
        };
    }
}

#[derive(Default)]
struct Bench {
    old: bool,
    delivery: Delivery,
    units: BTreeMap<Id, Unit>,
}

impl Backend for Arc<Mutex<Bench>> {
    fn answer(&self, op: &str, cx: &ActContext, args: &[u8]) -> Result<Vec<u8>, Refusal> {
        let mut bench = self.lock().unwrap();
        let Bench {
            old,
            delivery,
            units,
        } = &mut *bench;
        let state = match op {
            "describe" => {
                let mut offer = facts(id("machine"));
                offer.scopes = vec![UNIT_FORM];
                for (&key, unit) in units.iter() {
                    let cutoff_at = match unit.state {
                        ScopeState::Running { cutoff_at } => cutoff_at,
                        ScopeState::Stopping => None,
                        _ => continue,
                    };
                    offer.running.push(RunningHere { key, cutoff_at });
                }
                offer.devices = vec![card("gpu0", offer.running.first().map(|r| r.key))];
                return Ok(enc(&offer));
            }
            "launch" => {
                let ask: ScopeLaunch = decode(args);
                type UnitSpec = (String, ContentHash, Vec<(String, ContentHash)>, u32, u64);
                let (_, _, _, _, grace_ms): UnitSpec = decode(&ask.spec);
                let unit = units.entry(ask.key).or_insert(Unit {
                    args: ask.args,
                    grace_ms,
                    state: ScopeState::Running {
                        cutoff_at: ask.cutoff_at,
                    },
                    told: ScopeTold::default(),
                    signals: vec![],
                    stops: vec![],
                });
                &unit.state
            }
            "signal" => {
                let ask: ScopeSignal = decode(args);
                let unit = units.get_mut(&ask.key).unwrap();
                unit.signals.push((cx.at.0, ask.signal));
                &unit.state
            }
            "stop" => {
                // Legacy scopes accept only the bare key. An explicit grace byte breaks them.
                let ScopeStop { key, kind } = if *old {
                    let ScopeKey { key } = decode(args);
                    ScopeStop { key, kind: None }
                } else {
                    decode(args)
                };
                let mut expected = enc(&ScopeKey { key });
                if kind.is_some() {
                    assert!(!*old && kind == Some(Force));
                    expected.extend([1, 1]);
                }
                assert_eq!(args, expected);
                let unit = units.get_mut(&key).unwrap();
                unit.stops.push((cx.at.0, kind));
                if matches!(delivery, Delivery::Refused) {
                    return Err(Refusal::new(words::NO_SCOPE, "no stop reaches the unit"));
                }
                unit.told.stop = unit.told.stop.max(Some(kind.unwrap_or_default()));
                if matches!(delivery, Delivery::Accepted) {
                    unit.finish();
                } else {
                    unit.state = ScopeState::Stopping;
                    if matches!(delivery, Delivery::Pending) {
                        return Ok(enc(&ScopeState::CannotTell));
                    }
                }
                &unit.state
            }
            "look_up" => {
                let Some(unit) = units.get(&decode::<ScopeKey>(args).key) else {
                    return Ok(enc(&ScopeState::NotKnown));
                };
                if !*old {
                    return Ok(enc(&ScopeSeen {
                        state: unit.state.clone(),
                        told: Some(unit.told),
                    }));
                }
                &unit.state
            }
            "forget" => &ScopeState::NotKnown,
            "output" => return Ok(Vec::new()),
            _ => panic!("unexpected operation {op}"),
        };
        Ok(enc(state))
    }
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

struct Run {
    v: Vault,
    scope: Arc<Mutex<Bench>>,
    order: Id,
    key: Id,
}

impl Run {
    fn start(resumable: bool, grace: u64, cutoff: Option<u64>, old: bool) -> Self {
        let scope = Arc::new(Mutex::new(Bench {
            old,
            ..Bench::default()
        }));
        let ops = [
            "describe", "look_up", "output", "launch", "stop", "signal", "forget",
        ];
        let (bench, backend) = named(laboratory::STAND_IN, scope.clone(), &ops, &[]);
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(bench.clone(), backend);
        let mut v = Vault::open(build);
        v.install(&declaration());
        v.install(&bench);
        serving(&mut v);
        let pin = workload(resumable, grace, &[]);
        let order = order(&mut v, &pin, world(), |o| o.cutoff_ms = cutoff);
        let key = running(&mut v, order);
        Self {
            v,
            scope,
            order,
            key,
        }
    }

    fn unit(&self) -> Unit {
        self.scope.lock().unwrap().units[&self.key].clone()
    }

    fn delivery(&self, delivery: Delivery) {
        self.scope.lock().unwrap().delivery = delivery;
    }

    fn checkpoint(&self, delay: u64) -> CheckpointSeen {
        let [(at, Signal::Checkpoint(_))] = self.unit().signals[..] else {
            panic!("expected one checkpoint signal")
        };
        let saved = checkpoint(at + delay);
        let mut scope = self.scope.lock().unwrap();
        let unit = scope.units.get_mut(&self.key).unwrap();
        unit.told.checkpoint = Some(saved);
        saved
    }

    fn empty(&self) {
        let mut scope = self.scope.lock().unwrap();
        scope.units.get_mut(&self.key).unwrap().finish();
    }

    fn tick(&mut self, n: usize) {
        passes(&mut self.v, n);
    }

    fn next(&mut self) -> Id {
        order(&mut self.v, &workload(false, LONG, &[]), world(), |_| {})
    }

    fn ask(&mut self, kind: StopKind) -> OrderOutcome {
        self.v.owner(
            verbs::ORDER_CANCEL,
            &request(self.order, Some(kind)),
            world(),
        )
    }

    fn record(&mut self) -> CancelSeen {
        read(&mut self.v, self.order)
            .cancelled
            .expect("a stop was asked for")
    }

    fn active(&mut self, phase: AttemptPhase, next: Id) {
        let attempt = attempt(&mut self.v, self.order);
        assert_eq!((attempt.phase, attempt.end), (phase, None));
        assert_eq!(self.record().ended_by, None);
        assert!(
            read(&mut self.v, next).placements.is_empty(),
            "the device is held"
        );
    }

    fn closed(&mut self, kind: StopKind) -> CancelSeen {
        let seen = read(&mut self.v, self.order);
        assert_eq!(seen.state.state, OrderState::Cancelled);
        assert_eq!(seen.attempts.last().unwrap().1.phase, AttemptPhase::Ended);
        let record = seen.cancelled.unwrap();
        assert_eq!((record.kind, record.ended_by), (kind, Some(kind)));
        record
    }
}

fn attempt(v: &mut Vault, order: Id) -> AttemptRow {
    let [(n, attempt)]: [_; 1] = read(v, order).attempts.try_into().expect("one attempt");
    assert_eq!(n, 1);
    attempt
}

fn running(v: &mut Vault, order: Id) -> Id {
    passes(v, 3);
    let attempt = attempt(v, order);
    assert_eq!(attempt.phase, AttemptPhase::Running);
    attempt.key
}

fn request(order: Id, kind: Option<StopKind>) -> CancelRequest {
    CancelRequest {
        order,
        why: words::STOPPED,
        key: None,
        kind,
    }
}

#[test]
fn a_graceful_stop_waits_for_the_checkpoint_and_the_job_resumes_from_it() {
    let mut run = Run::start(true, LONG, None, false);
    run.ask(Graceful);
    let asked = run.record();
    assert_eq!((asked.kind, asked.ended_by), (Graceful, None));
    assert_eq!((asked.checkpoint_asked_at, asked.checkpoint), (None, None));
    run.tick(1);
    let told_at = run.record().checkpoint_asked_at.unwrap().0;
    run.tick(1);
    assert!(run.unit().stops.is_empty());
    assert_eq!(attempt(&mut run.v, run.order).phase, AttemptPhase::Running);
    let saved = run.checkpoint(40_000);
    assert_eq!(saved.at, Moment(told_at + 40_000));
    run.tick(3);
    let record = run.closed(Graceful);
    let unit = run.unit();
    let [(stopped_at, None)] = unit.stops[..] else {
        panic!("expected one graceful stop: {:?}", unit.stops)
    };
    assert!(stopped_at > saved.at.0 && stopped_at < told_at + LONG);
    assert_eq!(unit.signals.len(), 1);
    assert_eq!(record.checkpoint, Some(saved));
    assert!(saved.at > record.at);

    let from = ["--resume-from".to_string(), saved.digest.to_hex()];
    let resume = workload(true, LONG, &from);
    let next = order(&mut run.v, &resume, world(), |_| {});
    let resumed = running(&mut run.v, next);
    assert_ne!(resumed, run.key);
    assert_eq!(run.scope.lock().unwrap().units[&resumed].args, from);
}

#[test]
fn a_job_that_ignores_the_stop_holds_the_card_until_the_unit_is_empty() {
    let grace = 40_000;
    let mut run = Run::start(true, grace, None, false);
    run.delivery(Delivery::Stopping);
    let next = run.next();
    run.ask(Graceful);
    run.tick(2);
    assert!(run.unit().stops.is_empty());
    run.tick(1);
    let unit = run.unit();
    let [(stopped_at, None)] = unit.stops[..] else {
        panic!("expected one graceful stop: {:?}", unit.stops)
    };
    assert_eq!(unit.grace_ms, grace);
    assert!(stopped_at >= unit.signals[0].0 + grace);
    run.active(AttemptPhase::Stopping, next);
    run.tick(1);
    run.active(AttemptPhase::Stopping, next);
    assert!(run.v.now() < stopped_at + grace);
    run.v.machine.at(stopped_at + grace);
    run.empty();
    run.tick(2);
    assert_eq!(run.closed(Graceful).checkpoint, None);
    assert_eq!(run.unit().signals.len(), 1);
    run.tick(2);
    assert_eq!(read(&mut run.v, next).placements[0].1.devices, ["gpu0"]);
}

#[test]
fn a_stop_that_fails_stays_open_and_is_asked_again_until_the_unit_is_empty() {
    for kind in [Graceful, Force] {
        let mut run = Run::start(false, LONG, None, false);
        let next = run.next();
        run.delivery(Delivery::Refused);
        run.ask(kind);
        run.tick(3);
        assert_eq!(run.unit().stops.len(), 3, "asked at every pass");
        run.active(AttemptPhase::Running, next);
        assert_eq!(run.record().sent, None);

        run.delivery(Delivery::Pending);
        run.tick(3);
        run.active(AttemptPhase::Stopping, next);
        assert_eq!(run.record().sent, Some(kind));
        assert_eq!(
            read(&mut run.v, run.order).state.state,
            OrderState::Placed { n: 1 }
        );
        run.empty();
        run.tick(2);
        run.closed(kind);
    }
}

#[test]
fn a_force_stop_kills_at_once_with_no_checkpoint_and_no_grace() {
    let maximum = 7 * PASS;
    let mut run = Run::start(true, LONG, Some(maximum), false);
    let half = attempt(&mut run.v, run.order).started_at.0 + maximum / 2;
    while run.v.now() + PASS < half {
        run.tick(1);
    }
    assert!(run.unit().signals.is_empty());
    run.ask(Force);
    let asked_at = run.record().at.0;
    run.tick(1);
    assert!(run.v.now() >= half);
    let [(killed_at, Some(Force))] = run.unit().stops[..] else {
        panic!("expected one force stop")
    };
    assert!(killed_at < asked_at + 2 * PASS);
    run.tick(2);
    let record = run.closed(Force);
    assert!(run.unit().signals.is_empty());
    assert_eq!(
        (record.checkpoint_asked_at, record.checkpoint),
        (None, None)
    );
}

#[test]
fn a_force_overtakes_a_graceful_stop_and_nothing_takes_it_back() {
    for (resumable, writes) in [(true, false), (false, false), (true, true)] {
        let mut run = Run::start(resumable, LONG, None, false);
        run.delivery(Delivery::Stopping);
        let first = run.ask(Graceful);
        let asked = run.record();
        assert_eq!(run.ask(Graceful), first);
        assert_eq!(run.record(), asked);
        run.tick(1);
        let saved = writes.then(|| run.checkpoint(10_000));
        run.tick(1);
        let unit = run.unit();
        assert_eq!(unit.signals.len(), usize::from(resumable));
        assert_eq!(unit.stops.len(), usize::from(!resumable || writes));
        assert_eq!(run.record().ended_by, None);
        run.delivery(Delivery::Accepted);
        run.ask(Force);
        let forced = run.record();
        assert_eq!((forced.kind, forced.at), (Force, asked.at));
        for kind in [Graceful, Force, Graceful] {
            run.ask(kind);
            assert_eq!(run.record(), forced);
        }
        let forced_at = run.v.now();
        run.tick(1);
        let (killed_at, kind) = *run.unit().stops.last().expect("a stop");
        assert_eq!(kind, Some(Force));
        assert!(killed_at <= forced_at + PASS);
        run.tick(2);
        assert_eq!(run.closed(Force).checkpoint, saved);
        let after = run.unit();
        assert_eq!(after.stops.len(), unit.stops.len() + 1);
        assert_eq!(after.signals, unit.signals);
    }
}

type Course = (Vec<(u64, Signal)>, Vec<(u64, Option<StopKind>)>, CancelSeen);

fn course<T: Serialize>(resumable: bool, old: bool, stop: impl Fn(Id) -> T) -> Course {
    let mut run = Run::start(resumable, 40_000, None, old);
    let _: OrderOutcome = run.v.owner(verbs::ORDER_CANCEL, &stop(run.order), world());
    run.tick(7);
    let mut record = run.closed(Graceful);
    // Different vaults assign different keys and start at different times.
    let mut unit = run.unit();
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

    let mut run = Run::start(false, LONG, None, false);
    let unknown = (run.order, words::STOPPED, None::<Vec<u8>>, Some(2u8));
    let refusal = refused(run.v.owner_answer(verbs::ORDER_CANCEL, &unknown, world()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    run.tick(1);
    assert_eq!(read(&mut run.v, run.order).cancelled, None);
    assert_eq!(run.unit().stops, vec![]);
}

#[test]
fn either_kind_is_asked_with_the_power_to_cancel_and_with_no_other() {
    for kind in [None, Some(Graceful), Some(Force)] {
        let mut run = Run::start(false, LONG, None, false);
        let member = run.v.let_in("Bea", Some(world()));
        let nobody = run.v.let_in("Cem", None);
        let stop = request(run.order, kind);
        let by_nobody = run
            .v
            .call_as(&nobody.key, verbs::ORDER_CANCEL, &stop, world());
        assert_eq!(refused(by_nobody).word, Name::new("grant.missing_power"));
        assert_eq!(read(&mut run.v, run.order).cancelled, None);
        let asks = run.v.open_asks().len();
        let by_member = run
            .v
            .call_as(&member.key, verbs::ORDER_CANCEL, &stop, world());
        done(by_member, &verbs::ORDER_CANCEL);
        assert_eq!(run.v.open_asks().len(), asks, "nobody else is asked");
        run.tick(3);
        run.closed(kind.unwrap_or_default());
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
