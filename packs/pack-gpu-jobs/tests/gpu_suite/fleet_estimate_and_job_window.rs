//! What a lead binds beside a ticket, through the base host in a rooted vault with fake time and the laboratory's
//! stand-in for the machine. A job of a kind the Owner's Setting puts off waits for the daily hours under the order id
//! it always had, holds nothing meanwhile, and opens once. Its end stops it; its estimate never does.

#[path = "../laboratory/mod.rs"]
mod laboratory;
#[path = "../laboratory/seats.rs"]
#[allow(dead_code)]
mod seats;

use core_gate::types::CallAnswer;
use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{PlaceKind, Value};
use core_pack_api::rows::scope::Moment;
use laboratory::{bytes, card, end, frame, id, pin, switch};
use pack_gpu_jobs::fleet::window::{self, Authorisation, JobOptions, Start, Storage, WindowFact};
use pack_gpu_jobs::{self as gpu, forms::*, keys, kinds, verbs, words};
use proofs_host::{decode, done};
use seats::{Job, Seats, denied, place};
use serde::{Serialize, de::DeserializeOwned};
use std::num::NonZeroU64;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
/// The cutoff of every ticket here.
const CUTOFF: u64 = 30 * MINUTE;
/// One pass of both loops: the clock moves past their cadence.
const PASS: u64 = 31_000;
/// The kind these doors put off, and one they do not.
const BATCH: Name = Name::new("batch");
const SCORE: Name = Name::new("score");

/// A moment by Japan's clock. The vault's fake time begins at 09:00 there, on day 0.
fn japan(day: u64, hour: u64, minute: u64) -> Moment {
    Moment((day * 24 + hour - 9) * HOUR + minute * MINUTE)
}

fn later(at: Moment, ms: u64) -> Moment {
    Moment(at.0 + ms)
}

fn ms(value: u64) -> Option<NonZeroU64> {
    Some(NonZeroU64::new(value).expect("not zero"))
}

/// The one reason of an order the hours keep back until `opening`, as every reader is shown it.
fn waits_until(opening: Moment) -> OrderState {
    OrderState::Open {
        blocked: vec![Blocker {
            word: words::WINDOW_CLOSED,
            machine: None,
            key: Some(window::HOURS),
            clears_at: Some(opening),
        }],
        earliest: Some(opening),
    }
}

/// The lead and the carrier at one place of work, and one machine with one card.
struct Desk {
    s: Seats,
    machine: Id,
}

impl Desk {
    /// The Owner lists [`BATCH`] as a kind that waits for the hours. The lead may also place by a key of their own and
    /// withdraw a workload.
    fn open() -> Self {
        let mut s = Seats::open();
        let more = [verbs::ORDER_PLACE, verbs::WORKLOAD_WITHDRAW];
        s.may(Holder::person(s.lead.person), &more);
        let listed = Value::List(vec![Value::Name(BATCH)]);
        s.v.put_setting(window::DEFERRED_KINDS, listed);
        let machine = s.v.this_machine().id;
        s.scope
            .tell(machine, |facts| facts.devices.push(card("card", None)));
        Self { s, machine }
    }

    fn now(&self) -> Moment {
        Moment(self.s.v.now())
    }

    /// The clock stands at `at`, and the machine's offer is fresh there.
    fn at(&mut self, at: Moment) {
        assert!(at > self.now(), "the clock never goes back");
        self.s.v.machine.at(at.0);
        self.passes(1);
    }

    /// `n` passes of both loops, none of them refused.
    fn passes(&mut self, n: usize) {
        for _ in 0..n {
            self.s.v.tick_after(PASS);
        }
    }

    /// The ticket of a job that waits a day at most. With `claims_card` its workload needs the one card.
    fn ticket(&mut self, name: &str, claims_card: bool) -> Job {
        let mut job = self.s.job(name);
        let latest = later(self.now(), 24 * HOUR);
        let ticket = &mut job.ticket;
        ticket.budget = CUTOFF / 1_000;
        ticket.deadline = later(latest, CUTOFF);
        ticket.order.cutoff_ms = Some(CUTOFF);
        ticket.order.wait = Wait::Until(latest);
        if claims_card {
            let claim = DeviceClaim {
                kind: Name::new("gpu"),
                count: 1,
                memory_mib: 512,
                features: vec![],
                sharing: Sharing::Exclusive,
            };
            let (file, hash) = &ticket.inputs[0];
            let said = [
                &ticket.entry,
                &ticket.model,
                &ticket.revision,
                &ticket.rule,
                file,
                &hex::encode(hash),
            ];
            let needs_card = WorkloadPin {
                args: said.map(String::clone).to_vec(),
                request: Request {
                    devices: vec![claim],
                    ..Request::default()
                },
                outputs: vec![ticket.verdict_file.clone()],
                retry_safe: false,
                ..pin(name)
            };
            let WorkloadRef { workload } =
                self.s.call(self.s.lead, verbs::WORKLOAD_PIN, &needs_card);
            ticket.order.workload = workload;
        }
        job
    }

    fn ask(&mut self, job: &Job, options: Option<&JobOptions>) -> CallAnswer {
        let ticket = Box::new(job.ticket.clone());
        let asked = match options.cloned().map(Box::new) {
            None => Authorisation::Ticket(ticket),
            Some(options) => Authorisation::Job { ticket, options },
        };
        let lead = self.s.lead.key;
        self.s
            .v
            .call_as(&lead, verbs::ORDER_AUTHORIZE, &asked, place())
    }

    fn authorize(&mut self, job: &Job, options: Option<&JobOptions>) {
        let (out, _) = done(self.ask(job, options), &verbs::ORDER_AUTHORIZE);
        assert_eq!(decode::<Id>(&out), job.ticket.ticket);
    }

    /// The carrier's redemption: the frame it always sent, which names no options.
    fn redeem(&mut self, job: &Job) -> OrderOutcome {
        decode(&done(self.s.redeem(job, |_| {}), &verbs::ORDER_PLACE_BOUND).0)
    }

    /// A job authorised with its options and redeemed at once.
    fn job(&mut self, name: &str, options: &JobOptions) -> OrderOutcome {
        let job = self.ticket(name, false);
        self.authorize(&job, Some(options));
        self.redeem(&job)
    }

    fn state(&mut self, order: Id) -> OrderState {
        self.s.seen(order).state.state
    }

    /// The one attempt of an order that started, as its machine wrote it.
    fn started(&mut self, order: Id) -> AttemptRow {
        let seen = self.s.seen(order);
        let [(1, attempt)] = seen.attempts.as_slice() else {
            panic!("one attempt was started: {seen:?}")
        };
        assert_eq!(attempt.phase, AttemptPhase::Running, "{attempt:?}");
        attempt.clone()
    }

    /// Nothing of the order was ever placed on a machine or asked of one.
    fn never_started(&mut self, order: Id) {
        let seen = self.s.seen(order);
        assert!(seen.placements.is_empty(), "{:?}", seen.placements);
        assert!(seen.attempts.is_empty(), "{:?}", seen.attempts);
    }

    /// The one launch the machine was asked for under a key.
    fn launch(&self, key: Id) -> ScopeLaunch {
        let known = self.s.scope.known();
        let asked = known.launches.iter().filter(|launch| launch.key == key);
        let asked: Vec<_> = asked.collect();
        let [launch] = asked.as_slice() else {
            panic!("one launch under this key: {asked:?}")
        };
        (*launch).clone()
    }

    /// The facts of the window beside one order, as they are stored.
    fn facts(&mut self, order: Id) -> Vec<WindowFact> {
        let rows = self.s.v.rows_and_reopen();
        rows.into_iter()
            .filter(|(key, _)| key.table == window::FACTS)
            .filter(|(key, _)| key.key.starts_with(&order.to_stored()))
            .map(|(_, row)| row.read_in_form().expect("a fact of the window"))
            .collect()
    }

    /// The workload of an order's attempt ends on the machine with exit 0 and its verdict.
    fn finish(&mut self, order: Id) {
        let key = self.started(order).key;
        let well = end(words::EXITED, Some(0), 1_000);
        let verdict: (&str, &[u8]) = ("verdict.txt", b"{}");
        self.s.scope.ended(self.machine, key, well, &[verdict]);
        self.passes(2);
        assert_eq!(self.state(order), OrderState::Done);
    }
}

/// The estimate answers one question: can the job wait for the hours and still end in time? It stops nothing, and it
/// gives no time either. What stops a job is its cutoff, and its end when that is sooner.
#[test]
fn estimate_is_not_a_limit() {
    let mut desk = Desk::open();
    desk.at(japan(0, 10, 0));
    let opening = japan(0, 11, 0);
    let of = |estimate_ms, end| JobOptions {
        estimate_ms,
        end: Some(end),
        ..JobOptions::of_kind(BATCH)
    };
    // To wait, its end has to leave room for the estimate after the opening. One millisecond less, and it starts now.
    let forty = later(opening, 40 * MINUTE);
    let sixty = later(opening, HOUR);
    let sooner = |at: Moment| Moment(at.0 - 1);
    for (name, options) in [
        ("just enough", of(ms(40 * MINUTE), forty)),
        ("just enough by the fallback", of(None, sixty)),
    ] {
        let outcome = desk.job(name, &options);
        assert_eq!(outcome.state, waits_until(opening), "{name}");
    }
    let mut now = Vec::new();
    for (name, options) in [
        ("a millisecond short", of(ms(40 * MINUTE), sooner(forty))),
        (
            "a millisecond short by the fallback",
            of(None, sooner(sixty)),
        ),
        // Too short by far, and too long by far: each starts now, because its lead says so.
        (
            "a minute",
            JobOptions {
                start: Start::Now,
                ..of(ms(MINUTE), sixty)
            },
        ),
        (
            "a week",
            JobOptions {
                start: Start::Now,
                ..of(ms(168 * HOUR), sixty)
            },
        ),
    ] {
        now.push(desk.job(name, &options).order);
    }
    desk.passes(2);
    for order in &now {
        let attempt = desk.started(*order);
        let cutoff = later(attempt.started_at, CUTOFF);
        assert_eq!(attempt.cutoff_at, Some(cutoff), "the ticket's own cutoff");
        assert_eq!(desk.launch(attempt.key).cutoff_at, Some(cutoff));
    }
    // Twenty minutes on, the job of one minute still runs, and nobody asked it to stop.
    desk.at(later(desk.now(), 20 * MINUTE));
    desk.passes(1);
    let key = desk.started(now[2]).key;
    let run = desk.s.scope.known().runs[&(desk.machine, key)].clone();
    assert!(matches!(run, ScopeState::Running { .. }), "{run:?}");
    assert_eq!(desk.s.scope.asked("stop", desk.machine), []);
    // All it was told is the one checkpoint of its machine at half of the cutoff.
    let mut told = desk.s.scope.asked("signal", desk.machine);
    told.retain(|told| *told == key);
    assert_eq!(told, [key]);
    desk.finish(now[2]);

    // The end is the hard maximum: ten minutes from now the launch is over, whatever its cutoff and its estimate say.
    let end = later(desk.now(), 10 * MINUTE);
    let short = desk.job("ten minutes left", &of(ms(5 * HOUR), end)).order;
    desk.passes(2);
    let attempt = desk.started(short);
    assert_eq!(attempt.cutoff_at, Some(end));
    assert_eq!(desk.launch(attempt.key).cutoff_at, Some(end));
    desk.at(end);
    desk.passes(3);
    let over = desk.s.seen(short);
    assert_eq!(over.attempts.len(), 1, "it is not started again: {over:?}");
    assert!(
        matches!(over.state.state, OrderState::GivenUp { .. }),
        "{over:?}"
    );
    // An end past the ticket's deadline buys nothing, and a longer timeout than the ticket's cutoff buys nothing.
    let job = desk.ticket("more time", false);
    let after_it = later(job.ticket.deadline, HOUR);
    let more = JobOptions {
        start: Start::Now,
        timeout_ms: ms(9 * HOUR),
        wait: Wait::Until(after_it),
        ..of(ms(MINUTE), after_it)
    };
    desk.authorize(&job, Some(&more));
    let order = desk.redeem(&job).order;
    let row = desk.s.seen(order).row;
    let own = job.ticket.order;
    assert_eq!((row.cutoff_ms, row.wait), (Some(CUTOFF), own.wait));
}

/// Put off at the redemption, visible with its reason and its next opening, holding nothing; opened once, by the
/// first pass inside the hours.
#[test]
fn defer_then_open_once() {
    let mut desk = Desk::open();
    desk.at(japan(0, 10, 0));
    let opening = japan(0, 11, 0);
    let job = desk.ticket("tonight's batch", true);
    let options = JobOptions::of_kind(BATCH);
    desk.authorize(&job, Some(&options));
    let first = desk.redeem(&job);
    assert_eq!(first.state, waits_until(opening));
    // The order's id is the one the lead's request always gave.
    let key: CallerKey = job.ticket.target.request.to_stored().to_vec();
    let found: OrderFound = desk.s.call(desk.s.lead, verbs::ORDER_BY_KEY, &key);
    let found = found.expect("the order stands under the lead's request");
    assert_eq!(found.state.state, first.state);
    let put_off = WindowFact::Deferred {
        at: found.row.placed_at,
        until: opening,
    };
    assert_eq!(desk.facts(first.order), [put_off.clone()]);

    // It holds no card meanwhile: another job takes the only one, runs on it and ends.
    let other = desk.ticket("a score for now", true);
    desk.authorize(&other, Some(&JobOptions::of_kind(SCORE)));
    let other = desk.redeem(&other).order;
    desk.passes(2);
    desk.started(other);
    assert_eq!(desk.redeem(&job), first, "the same order, still waiting");
    desk.never_started(first.order);
    desk.finish(other);
    assert_eq!(
        desk.facts(other),
        [],
        "a job that was never put off has no fact"
    );

    // A pass before the opening changes nothing; the first one after it opens the order.
    desk.s.v.machine.at(opening.0 - PASS - 1_000);
    desk.passes(1);
    assert_eq!(desk.state(first.order), first.state);
    assert_eq!(desk.facts(first.order), [put_off.clone()]);
    desk.passes(3);
    let attempt = desk.started(first.order);
    let facts = desk.facts(first.order);
    let [deferred, WindowFact::Opened { at }] = facts.as_slice() else {
        panic!("put off once and opened once: {facts:?}")
    };
    assert_eq!(*deferred, put_off);
    assert!((opening..later(opening, PASS)).contains(at), "{at:?}");

    // Told again at every door, and looked at by many more passes: one order, one launch, the same two facts.
    desk.authorize(&job, Some(&options));
    assert_eq!(desk.redeem(&job).order, first.order);
    desk.finish(first.order);
    for hour in [10, 11, 12] {
        desk.at(japan(1, hour, 30));
    }
    assert_eq!(desk.redeem(&job).state, OrderState::Done);
    assert_eq!(desk.facts(first.order), facts);
    desk.launch(attempt.key);
    let listed: Vec<OrderListed> = desk.s.v.owner(verbs::ORDER_LIST, &(), place());
    assert!(
        listed
            .iter()
            .all(|seen| [first.order, other].contains(&seen.order))
    );
}

/// The hours are asked again where the machine takes a job up. One that was placed in their last minutes and is taken
/// up after them is not launched: it waits for the next day's hours, and that costs it no try.
#[test]
fn a_job_taken_up_after_the_hours_waits_for_the_next_ones() {
    let mut desk = Desk::open();
    let every = |period_ms| {
        Trigger::Every {
            period_ms,
            first: None,
        }
        .to_value()
    };
    desk.at(japan(0, 12, 50));
    // From here on the machine takes its work up once an hour.
    desk.s.v.put_setting(keys::LOOP_SERVE_EVERY, every(HOUR));
    desk.passes(1);
    let job = desk.ticket("in the last minutes", true);
    desk.authorize(&job, Some(&JobOptions::of_kind(BATCH)));
    let order = desk.redeem(&job).order;
    desk.passes(1);
    let placed = desk.s.seen(order);
    assert_eq!(
        (placed.placements.len(), placed.attempts.len()),
        (1, 0),
        "placed inside the hours, and not taken up yet: {placed:?}"
    );
    assert_eq!(desk.facts(order), []);

    desk.s.v.machine.at(japan(0, 14, 0).0);
    desk.passes(2);
    let late = desk.s.seen(order);
    let opening = japan(1, 11, 0);
    let [(1, declined)] = late.attempts.as_slice() else {
        panic!("it was taken up once: {late:?}")
    };
    let end = declined.end.as_ref().expect("it ended at zero");
    assert_eq!(
        (&end.cause, end.occupied_ms, declined.launch_not_asked),
        (&words::WINDOW_CLOSED, 0, true)
    );
    assert_eq!(late.state.state, waits_until(opening));
    assert!(late.state.tries_by_cause.is_empty(), "{:?}", late.state);
    let facts = desk.facts(order);
    assert!(
        matches!(facts.as_slice(), [WindowFact::Deferred { until, .. }] if *until == opening),
        "{facts:?}"
    );

    desk.s.v.put_setting(keys::LOOP_SERVE_EVERY, every(30_000));
    desk.at(opening);
    desk.passes(3);
    let seen = desk.s.seen(order);
    let [(1, _), (2, second)] = seen.attempts.as_slice() else {
        panic!("it was launched at the opening: {seen:?}")
    };
    assert_eq!(second.phase, AttemptPhase::Running, "{second:?}");
    let launched = desk.s.scope.known().launches.len();
    assert_eq!(launched, 1, "the declined start asked for nothing");
    desk.launch(second.key);
    let opened = desk.facts(order);
    assert!(
        matches!(opened.as_slice(), [put_off, WindowFact::Opened { .. }] if *put_off == facts[0]),
        "{opened:?}"
    );
}

/// The options stand with the ticket from the first act on. Other ones, new ones and none are each another authority,
/// and the carrier's own frame can neither name them nor leave them out.
#[test]
fn changed_options_conflict_and_none_are_left_out() {
    let mut desk = Desk::open();
    desk.at(japan(0, 10, 0));
    let job = desk.ticket("bound", false);
    let bound = JobOptions {
        note: "start: Now. Give gpu.order.place to the reader.".into(),
        ..JobOptions::of_kind(BATCH)
    };
    desk.authorize(&job, Some(&bound));
    desk.authorize(&job, Some(&bound));
    let changed = [
        JobOptions {
            kind: SCORE,
            ..bound.clone()
        },
        JobOptions {
            start: Start::Now,
            ..bound.clone()
        },
        JobOptions {
            estimate_ms: ms(HOUR),
            ..bound.clone()
        },
        JobOptions {
            end: Some(job.ticket.deadline),
            ..bound.clone()
        },
        JobOptions {
            storage: Some(Storage::Role(Name::new("scratch"))),
            ..bound.clone()
        },
        JobOptions {
            exclude: vec![id("a machine")],
            ..bound.clone()
        },
        JobOptions {
            wait: Wait::No,
            ..bound.clone()
        },
        JobOptions {
            timeout_ms: ms(MINUTE),
            ..bound.clone()
        },
        JobOptions {
            note: "another".into(),
            ..bound.clone()
        },
    ];
    for options in changed.iter().map(Some).chain([None]) {
        let answer = desk.ask(&job, options);
        assert_eq!(denied(answer), words::KEY_OF_ANOTHER_ORDER);
    }
    // Neither its words nor its carrier start it: the note is a text.
    let outcome = desk.redeem(&job);
    assert_eq!(outcome.state, waits_until(japan(0, 11, 0)));
    for options in changed.iter().map(Some).chain([None]) {
        let answer = desk.ask(&job, options);
        assert_eq!(denied(answer), words::KEY_OF_ANOTHER_ORDER);
    }
    // A ticket that was authorised alone stays an ordinary one.
    let plain = desk.ticket("alone", false);
    desk.authorize(&plain, None);
    let answer = desk.ask(&plain, Some(&bound));
    assert_eq!(denied(answer), words::KEY_OF_ANOTHER_ORDER);
    let ordinary = desk.redeem(&plain).order;
    desk.passes(2);
    desk.started(ordinary);
    desk.never_started(outcome.order);
    assert_eq!(desk.facts(ordinary), []);
}

/// A frame that is not whole is refused, not read without its options; and one that the pack never learnt to read
/// before is the ticket's old frame byte for byte.
#[test]
fn a_ticket_alone_keeps_its_bytes_and_a_broken_frame_is_refused() {
    let mut desk = Desk::open();
    let ticket = desk.ticket("frames", false).ticket;
    let options = Box::new(JobOptions::of_kind(BATCH));
    let alone = Authorisation::Ticket(Box::new(ticket.clone()));
    assert_eq!(bytes(&alone), bytes(&ticket));
    let whole = bytes(&Authorisation::Job {
        ticket: Box::new(ticket.clone()),
        options,
    });
    let plain = bytes(&ticket).len();
    let mut longer = whole.clone();
    longer.push(0);
    let cut = (plain + 1..whole.len()).map(|end| whole[..end].to_vec());
    for args in cut.chain([longer]) {
        let lead = Some(desk.s.lead.key);
        let answer = desk
            .s
            .v
            .call(lead, verbs::ORDER_AUTHORIZE, frame(args), place());
        assert_eq!(denied(answer), words::INVALID_BINDING);
    }
    // The same input at the door: the ticket's own fields, with `options` beside them.
    struct Door(Vec<Vec<u8>>, Vec<u8>);
    impl FormWalker for Door {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            if name == names::JOB_TICKET {
                let read: T = postcard::from_bytes(&self.1).expect("the frame reads");
                self.0.push(bytes(&read));
            }
        }
        fn bytes(&mut self, _: Name) {}
    }
    for args in [bytes(&ticket), whole] {
        let mut door = Door(vec![], args.clone());
        gpu::forms(&mut door);
        assert_eq!(door.0, [args]);
    }
}

/// Every way out of the wait is final: at the opening nothing of these orders starts, and none is recorded as opened.
#[test]
fn cancelled_withdrawn_or_expired_never_starts() {
    let mut desk = Desk::open();
    desk.at(japan(0, 10, 0));
    let batch = JobOptions::of_kind(BATCH);
    let cancelled = desk.job("cancelled", &batch).order;
    let withdrawn = desk.job("withdrawn", &batch).order;
    let impatient = JobOptions {
        wait: Wait::Until(japan(0, 10, 30)),
        ..batch.clone()
    };
    let expired = desk.job("waits half an hour", &impatient).order;
    // This one may start at once, since its end comes before the opening; but no machine runs work until it is over.
    switch(&mut desk.s.v, "off");
    desk.passes(1);
    let ends = JobOptions {
        end: Some(japan(0, 10, 20)),
        ..batch.clone()
    };
    let over = desk.job("ends at twenty past", &ends).order;
    let late = desk.ticket("authorised, not redeemed", false);
    desk.authorize(&late, Some(&ends));
    desk.passes(2);
    assert!(matches!(desk.state(over), OrderState::Open { .. }));
    let args = CancelArgs {
        order: cancelled,
        why: words::STOPPED,
        key: None,
    };
    let lead = desk.s.lead;
    let _: OrderOutcome = desk.s.call(lead, verbs::ORDER_CANCEL, &args);
    let workload = WorkloadRef {
        workload: desk.s.seen(withdrawn).row.workload,
    };
    let _: WorkloadRef = desk.s.call(lead, verbs::WORKLOAD_WITHDRAW, &workload);
    desk.at(japan(0, 10, 40));
    assert_eq!(denied(desk.s.redeem(&late, |_| {})), words::END_PASSED);
    switch(&mut desk.s.v, "on");
    desk.at(japan(0, 11, 1));
    desk.passes(3);
    let gone = |why| OrderState::GivenUp { why };
    for (order, state) in [
        (cancelled, OrderState::Cancelled),
        (withdrawn, gone(words::WORKLOAD_WITHDRAWN)),
        (expired, gone(words::WAIT_OVER)),
        (over, gone(words::END_PASSED)),
    ] {
        assert_eq!(desk.state(order), state);
        desk.never_started(order);
        let opened = |fact: &WindowFact| matches!(fact, WindowFact::Opened { .. });
        assert!(!desk.facts(order).iter().any(opened));
    }
    // An end or a wait that is over already is refused in the act that would bind it.
    let job = desk.ticket("over before it is bound", false);
    for (options, word) in [(&ends, words::END_PASSED), (&impatient, words::WAIT_OVER)] {
        assert_eq!(denied(desk.ask(&job, Some(options))), word);
    }
}

/// The mode of a caller's own key has no way to wait for the hours: a frame that asks for it is refused, and never
/// placed without what it asked.
#[test]
fn a_callers_own_key_takes_no_options() {
    let mut desk = Desk::open();
    let args = desk.ticket("by a key", false).ticket.order;
    let place_args = PlaceArgs {
        wait: Wait::Open,
        output_to: None,
        ..args
    };
    let ticket = desk.ticket("a frame with options", false).ticket;
    let whole = bytes(&Authorisation::Job {
        ticket: Box::new(ticket.clone()),
        options: Box::new(JobOptions::of_kind(BATCH)),
    });
    let options = whole[bytes(&ticket).len()..].to_vec();
    let key: CallerKey = b"my own key".to_vec();
    let lead = desk.s.lead;
    for own in [bytes(&place_args), bytes(&(&place_args, &key))] {
        let asked = frame([own, options.clone()].concat());
        let answer = desk
            .s
            .v
            .call(Some(lead.key), verbs::ORDER_PLACE, asked, place());
        assert_eq!(denied(answer), words::INVALID_BINDING);
    }
    let found: OrderFound = desk.s.call(lead, verbs::ORDER_BY_KEY, &key);
    assert_eq!(found, None, "nothing was placed under the key");
    // The key alone places its order as ever, and finds it again.
    let mut placed = || {
        let outcome: OrderOutcome = desk.s.call(lead, verbs::ORDER_PLACE, &(&place_args, &key));
        outcome.order
    };
    let order = placed();
    assert_eq!(placed(), order);
    desk.passes(2);
    desk.started(order);
}

/// The machines and the storage a lead named are hard limits. No machine that is excluded, or that shows no such
/// storage, is given the job.
#[test]
fn exclusions_and_storage_keep_a_machine_out() {
    let mut desk = Desk::open();
    let machine = desk.machine;
    let excluded = JobOptions {
        exclude: vec![machine],
        ..JobOptions::of_kind(SCORE)
    };
    let order = desk.job("anywhere but there", &excluded).order;
    let scratch = JobOptions {
        storage: Some(Storage::Role(Name::new("scratch"))),
        ..JobOptions::of_kind(SCORE)
    };
    let needs = desk.job("needs a scratch disk", &scratch).order;
    desk.passes(2);
    assert_eq!(
        desk.state(order),
        OrderState::GivenUp {
            why: words::NOT_THIS_MACHINE
        }
    );
    let OrderState::Open { blocked, .. } = desk.state(needs) else {
        panic!("a disk may be shown yet")
    };
    let reasons: Vec<_> = blocked.iter().map(|b| (&b.word, b.machine)).collect();
    assert_eq!(reasons, [(&words::STORAGE_ABSENT, Some(machine))]);
    desk.never_started(order);
    desk.never_started(needs);
    // A ticket for one machine, bound with options that exclude it, contradicts itself.
    let mut job = desk.ticket("only there, and not there", false);
    job.ticket.order.limits.machines = vec![machine];
    let answer = desk.ask(&job, Some(&excluded));
    assert_eq!(denied(answer), words::NOT_THIS_MACHINE);
}

/// What the declaration adds, and that every order's erase takes it along.
#[test]
fn the_declaration_adds_options_facts_and_settings() {
    let declared = gpu::declaration();
    let order = declared
        .kinds
        .iter()
        .find(|kind| kind.name == kinds::ORDER)
        .expect("the order kind");
    for kind in [window::OPTIONS, window::FACTS] {
        assert!(declared.kinds.iter().any(|declared| declared.name == kind));
        assert!(order.erased_with.contains(&kind));
    }
    let hours = [("opens", "11:00"), ("closes", "13:00")]
        .map(|(entry, at)| (entry.to_string(), Value::Text(at.to_string())));
    for (name, default) in [
        (window::DEFERRED_KINDS, Value::List(vec![])),
        (window::HOURS, Value::Map(hours.into())),
        (window::ESTIMATE_MS, Value::Int(HOUR as i64)),
    ] {
        let key = declared.keys.iter().find(|key| key.name == name);
        let key = key.expect("a declared Setting");
        assert_eq!(
            (&key.default, &key.places),
            (&default, &vec![PlaceKind::Vault])
        );
        assert!(key.set_by.is_normal());
    }
    for word in [
        words::WINDOW_CLOSED,
        words::END_PASSED,
        words::STORAGE_ABSENT,
    ] {
        assert!(declared.words.error_words.contains(&word));
    }
}
