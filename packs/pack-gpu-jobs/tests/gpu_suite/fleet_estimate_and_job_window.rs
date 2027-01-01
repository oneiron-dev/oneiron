//! A ticket can wait for Japan's daily window. Only its end or cutoff stops a run.

use crate::laboratory::{
    Machine, Rows, bytes, card, end, every, exclusive_gpu, frame, id, switch, world,
};
use crate::seats::{Job, Seats, denied, elsewhere, place};
use core_gate::types::CallAnswer;
use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::{PlaceKind, Value};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Row, RowKey};
use pack_gpu_jobs::fleet::window::{self, Authorisation, JobOptions, Start, Storage, WindowFact};
use pack_gpu_jobs::{self as gpu, forms::*, jobs, keys, kinds, verbs, words};
use proofs_host::{decode, done};
use serde::{Serialize, de::DeserializeOwned};
use std::num::NonZeroU64;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const CUTOFF: u64 = 30 * MINUTE;
// Just beyond both loops' cadence.
const PASS: u64 = 31_000;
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

struct Desk {
    s: Seats,
    machine: Id,
}

impl Desk {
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

    fn at(&mut self, at: Moment) {
        assert!(at > self.now());
        self.s.v.machine.at(at.0);
        self.passes(1);
    }

    fn passes(&mut self, n: usize) {
        for _ in 0..n {
            self.s.v.tick_after(PASS);
        }
    }

    fn ticket(&mut self, name: &str, claims_card: bool) -> Job {
        let s = &mut self.s;
        let mut job = s.job_with(s.lead, s.grant, name, false, |pin| {
            if claims_card {
                pin.request.devices.push(exclusive_gpu(512));
            }
        });
        let latest = later(self.now(), 24 * HOUR);
        let ticket = &mut job.ticket;
        ticket.budget = CUTOFF / 1_000;
        ticket.deadline = later(latest, CUTOFF);
        ticket.order.cutoff_ms = Some(CUTOFF);
        ticket.order.wait = Wait::Until(latest);
        job
    }

    fn ask(&mut self, job: &Job, options: Option<&JobOptions>) -> CallAnswer {
        let lead = self.s.lead.key;
        let asked = authorization(&job.ticket, options);
        self.s
            .v
            .call_as(&lead, verbs::ORDER_AUTHORIZE, &asked, place())
    }

    fn authorize(&mut self, job: &Job, options: Option<&JobOptions>) {
        let (out, _) = done(self.ask(job, options), &verbs::ORDER_AUTHORIZE);
        assert_eq!(decode::<Id>(&out), job.ticket.ticket);
    }

    fn redeem(&mut self, job: &Job) -> OrderOutcome {
        decode(&done(self.s.redeem(job, |_| {}), &verbs::ORDER_PLACE_BOUND).0)
    }

    fn job(&mut self, name: &str, options: &JobOptions) -> OrderOutcome {
        let job = self.ticket(name, false);
        self.authorize(&job, Some(options));
        self.redeem(&job)
    }

    fn state(&mut self, order: Id) -> OrderState {
        self.s.seen(order).state.state
    }

    fn started(&mut self, order: Id) -> AttemptRow {
        let seen = self.s.seen(order);
        let [(number, attempt)]: [_; 1] = seen.attempts.try_into().expect("one attempt");
        assert_eq!(number, 1);
        assert_eq!(attempt.phase, AttemptPhase::Running, "{attempt:?}");
        attempt
    }

    fn never_started(&mut self, order: Id) {
        let seen = self.s.seen(order);
        assert!(
            seen.placements.is_empty() && seen.attempts.is_empty(),
            "{seen:?}"
        );
    }

    fn launch(&self, key: Id) -> ScopeLaunch {
        let known = self.s.scope.known();
        let mut asked = known.launches.iter().filter(|launch| launch.key == key);
        let launch = asked.next().expect("a launch");
        assert!(asked.next().is_none(), "duplicate launch for {key:?}");
        launch.clone()
    }

    fn facts(&mut self, order: Id) -> Vec<WindowFact> {
        self.s
            .v
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| {
                key.table == window::FACTS && key.key.starts_with(&order.to_stored())
            })
            .map(|(_, row)| row.read_in_form().expect("a window fact"))
            .collect()
    }

    fn finish(&mut self, order: Id) {
        let key = self.started(order).key;
        let well = end(words::EXITED, Some(0), 1_000);
        let verdict: (&str, &[u8]) = ("verdict.txt", b"{}");
        self.s.scope.ended(self.machine, key, well, &[verdict]);
        self.passes(2);
        assert_eq!(self.state(order), OrderState::Done);
    }
}

fn authorization(ticket: &JobTicket, options: Option<&JobOptions>) -> Authorisation {
    let ticket = Box::new(ticket.clone());
    match options {
        Some(options) => Authorisation::Job {
            ticket,
            options: Box::new(options.clone()),
        },
        None => Authorisation::Ticket(ticket),
    }
}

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
    // On either side of the same one-millisecond boundary, with and without a supplied estimate.
    let edges = [
        ("explicit", ms(40 * MINUTE), 40 * MINUTE),
        ("fallback", None, HOUR),
    ];
    for (name, estimate, room) in edges {
        let options = of(estimate, later(opening, room));
        assert_eq!(
            desk.job(name, &options).state,
            waits_until(opening),
            "{name}"
        );
    }
    let short = edges.map(|(name, estimate, room)| {
        let options = of(estimate, later(opening, room - 1));
        desk.job(&format!("{name} short"), &options).order
    });
    let [minute, week] = [MINUTE, 168 * HOUR].map(|estimate| {
        let mut options = of(ms(estimate), later(opening, HOUR));
        options.start = Start::Now;
        desk.job(&format!("start now {estimate}"), &options).order
    });
    desk.passes(2);
    for order in short.into_iter().chain([minute, week]) {
        let attempt = desk.started(order);
        let cutoff = later(attempt.started_at, CUTOFF);
        assert_eq!(attempt.cutoff_at, Some(cutoff), "the ticket's own cutoff");
        assert_eq!(desk.launch(attempt.key).cutoff_at, Some(cutoff));
    }
    desk.at(later(desk.now(), 20 * MINUTE));
    desk.passes(1);
    let key = desk.started(minute).key;
    assert!(matches!(
        desk.s.scope.known().runs[&(desk.machine, key)],
        ScopeState::Running { .. }
    ));
    assert_eq!(desk.s.scope.asked("stop", desk.machine), []);
    let signals = desk.s.scope.asked("signal", desk.machine);
    assert_eq!(signals.iter().filter(|&&asked| asked == key).count(), 1);
    desk.finish(minute);

    let end = later(desk.now(), 10 * MINUTE);
    let short = desk.job("ten minutes left", &of(ms(5 * HOUR), end)).order;
    desk.passes(2);
    let attempt = desk.started(short);
    assert_eq!(attempt.cutoff_at, Some(end));
    assert_eq!(desk.launch(attempt.key).cutoff_at, Some(end));
    desk.at(end);
    desk.passes(3);
    let over = desk.s.seen(short);
    assert_eq!(over.attempts.len(), 1);
    assert!(
        matches!(over.state.state, OrderState::GivenUp { .. }),
        "{over:?}"
    );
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
    let key: CallerKey = job.ticket.target.request.to_stored().to_vec();
    let found: OrderFound = desk.s.call(desk.s.lead, verbs::ORDER_BY_KEY, &key);
    let found = found.expect("the order stands under the lead's request");
    assert_eq!(found.order, first.order);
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
    assert!(desk.facts(other).is_empty());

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
    for seen in listed {
        assert!([first.order, other].contains(&seen.order));
    }
}

#[test]
fn the_hours_are_open_at_their_first_moment_and_closed_at_their_last() {
    let (opening, closing) = (japan(1, 11, 0), japan(1, 13, 0));
    let tomorrow = japan(2, 11, 0);
    let ready = OrderState::Open {
        earliest: None,
        blocked: Vec::new(),
    };
    for (now, expected) in [
        (japan(1, 0, 0), waits_until(opening)),
        (Moment(opening.0 - 1), waits_until(opening)),
        (opening, ready.clone()),
        (Moment(closing.0 - 1), ready),
        (closing, waits_until(tomorrow)),
        (japan(1, 23, 59), waits_until(tomorrow)),
    ] {
        let mut desk = Desk::open();
        desk.s.v.machine.at(now.0 - MINUTE);
        let job = desk.ticket("batch", false);
        desk.authorize(&job, Some(&JobOptions::of_kind(BATCH)));
        // A signed Vault call advances the clock by 10 ms.
        desk.s.v.machine.at(now.0 - 10);
        let order = desk.redeem(&job);
        assert_eq!(desk.now(), now);
        assert_eq!(order.state, expected, "{now:?}");
    }
}

#[test]
fn a_job_taken_up_after_the_hours_waits_for_the_next_ones() {
    let mut desk = Desk::open();
    desk.at(japan(0, 12, 50));
    // From here on the machine takes its work up once an hour.
    desk.s.v.put_setting(keys::LOOP_SERVE_EVERY, every(HOUR));
    desk.passes(1);
    let job = desk.ticket("in the last minutes", true);
    desk.authorize(&job, Some(&JobOptions::of_kind(BATCH)));
    let order = desk.redeem(&job).order;
    desk.passes(1);
    let placed = desk.s.seen(order);
    assert_eq!((placed.placements.len(), placed.attempts.len()), (1, 0));
    assert_eq!(desk.facts(order), []);

    desk.s.v.machine.at(japan(0, 14, 0).0);
    desk.passes(2);
    let late = desk.s.seen(order);
    let opening = japan(1, 11, 0);
    let [(1, declined)] = late.attempts.as_slice() else {
        panic!("it was taken up once: {late:?}")
    };
    let end = declined.end.as_ref().expect("it ended at zero");
    assert_eq!(end.cause, words::WINDOW_CLOSED);
    assert_eq!((end.occupied_ms, declined.launch_not_asked), (0, true));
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
    let conflicts = |desk: &mut Desk| {
        let mut reject = |change: fn(&mut JobOptions, &JobTicket)| {
            let mut options = bound.clone();
            change(&mut options, &job.ticket);
            let answer = desk.ask(&job, Some(&options));
            assert_eq!(denied(answer), words::KEY_OF_ANOTHER_ORDER, "{options:?}");
        };
        reject(|o, _| o.kind = SCORE);
        reject(|o, _| o.start = Start::Now);
        reject(|o, _| o.estimate_ms = ms(HOUR));
        reject(|o, ticket| o.end = Some(ticket.deadline));
        reject(|o, _| o.storage = Some(Storage::Role(Name::new("scratch"))));
        reject(|o, _| o.exclude = vec![id("a machine")]);
        reject(|o, _| o.wait = Wait::No);
        reject(|o, _| o.timeout_ms = ms(MINUTE));
        reject(|o, _| o.note = "another".into());
        assert_eq!(denied(desk.ask(&job, None)), words::KEY_OF_ANOTHER_ORDER);
    };
    conflicts(&mut desk);
    let outcome = desk.redeem(&job);
    assert_eq!(outcome.state, waits_until(japan(0, 11, 0)));
    conflicts(&mut desk);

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

#[test]
fn a_ticket_alone_keeps_its_bytes_and_a_broken_frame_is_refused() {
    let mut desk = Desk::open();
    let ticket = desk.ticket("frames", false).ticket;
    let bare = bytes(&ticket);
    assert_eq!(bytes(&authorization(&ticket, None)), bare);
    let whole = bytes(&authorization(&ticket, Some(&JobOptions::of_kind(BATCH))));
    let plain = bare.len();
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
    struct Door<'a>(&'a [u8], usize);
    impl FormWalker for Door<'_> {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            if name == names::JOB_TICKET {
                let read: T = decode(self.0);
                assert_eq!(bytes(&read), self.0);
                self.1 += 1;
            }
        }
        fn bytes(&mut self, _: Name) {}
    }
    for args in [bare, whole] {
        let mut door = Door(&args, 0);
        gpu::forms(&mut door);
        assert_eq!(door.1, 1);
    }
}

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
    let job = desk.ticket("over before it is bound", false);
    for (options, word) in [(&ends, words::END_PASSED), (&impatient, words::WAIT_OVER)] {
        assert_eq!(denied(desk.ask(&job, Some(options))), word);
    }
}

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
    let whole = bytes(&authorization(&ticket, Some(&JobOptions::of_kind(BATCH))));
    let options = &whole[bytes(&ticket).len()..];
    let key: CallerKey = b"my own key".to_vec();
    let lead = desk.s.lead;
    for own in [bytes(&place_args), bytes(&(&place_args, &key))] {
        let asked = frame([own.as_slice(), options].concat());
        let answer = desk
            .s
            .v
            .call(Some(lead.key), verbs::ORDER_PLACE, asked, place());
        assert_eq!(denied(answer), words::INVALID_BINDING);
    }
    let found: OrderFound = desk.s.call(lead, verbs::ORDER_BY_KEY, &key);
    assert_eq!(found, None, "nothing was placed under the key");
    let mut placed = || {
        let outcome: OrderOutcome = desk.s.call(lead, verbs::ORDER_PLACE, &(&place_args, &key));
        outcome.order
    };
    let order = placed();
    assert_eq!(placed(), order);
    desk.passes(2);
    desk.started(order);
}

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
    let mut job = desk.ticket("only there, and not there", false);
    job.ticket.order.limits.machines = vec![machine];
    let answer = desk.ask(&job, Some(&excluded));
    assert_eq!(denied(answer), words::NOT_THIS_MACHINE);
}

#[test]
fn the_declaration_adds_options_facts_and_settings() {
    let declared = gpu::declaration();
    let order = declared
        .kinds
        .iter()
        .find(|kind| kind.name == kinds::ORDER)
        .unwrap();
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
        let key = declared.keys.iter().find(|key| key.name == name).unwrap();
        assert_eq!(key.default, default, "{name}");
        assert_eq!(key.places, [PlaceKind::Vault], "{name}");
        assert!(key.set_by.is_normal());
    }
    use words::{END_PASSED, STORAGE_ABSENT, WINDOW_CLOSED};
    for word in [WINDOW_CLOSED, END_PASSED, STORAGE_ABSENT] {
        assert!(declared.words.error_words.contains(&word), "{word}");
    }
}

type SnapshotRows = Vec<(RowKey, Row)>;

impl Desk {
    fn with_card(name: &str, options: &JobOptions) -> (Desk, Id) {
        let mut desk = Self::open();
        desk.at(japan(0, 10, 30));
        let job = desk.ticket(name, true);
        desk.authorize(&job, Some(options));
        let order = desk.redeem(&job).order;
        (desk, order)
    }

    fn snapshot(&mut self) -> SnapshotRows {
        self.s
            .v
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table != kinds::OFFER)
            .collect()
    }
}

/// Replay signed orders with alternative machine reports at the same instant.
fn replay(
    snapshot: &SnapshotRows,
    at: Moment,
    machines: impl IntoIterator<Item = Machine>,
) -> (PassReport, Rows) {
    let mut rows = Rows::new(snapshot.clone());
    rows.settings.insert(
        window::DEFERRED_KINDS,
        Value::List(vec![Value::Name(BATCH)]),
    );
    rows.at = at.0;
    for machine in machines {
        rows.tell(&machine);
    }
    let pass = rows.run(pack_holder(&gpu::PACK), world(), jobs::LOOP_PLACE, &());
    (pass, rows)
}

fn after(rows: &Rows, order: Id) -> OrderSeen {
    let who = pack_holder(&gpu::PACK);
    let read = rows
        .call(who, place(), verbs::ORDER_READ, &OrderRef { order })
        .unwrap();
    let seen: OrderSeen = decode(&read.output);
    assert_eq!(seen.order, order);
    assert!(
        seen.attempts.is_empty() && seen.placements.is_empty(),
        "{seen:?}"
    );
    seen
}

fn reasons(rows: &Rows, order: Id) -> Vec<(Name, Option<Id>)> {
    let state = after(rows, order).state.state;
    let OrderState::Open { blocked, .. } = state else {
        panic!("expected {order:?} to be open, got {state:?}")
    };
    blocked.into_iter().map(|b| (b.word, b.machine)).collect()
}

fn machine(name: &str, at: Moment, held: bool) -> Machine {
    let mut m = Machine::idle(id(name), at);
    m.offer.facts.devices = vec![card("gpu", held.then(|| id("another job")))];
    m.reports = false;
    m.marks = false;
    m
}

#[test]
fn a_deferred_job_holds_no_card_and_its_machine_is_chosen_at_the_opening() {
    let (mut desk, batch) = Desk::with_card("batch", &JobOptions::of_kind(BATCH));
    let only_batch = desk.snapshot();
    let urgent = desk.ticket("urgent", true);
    desk.authorize(&urgent, None);
    let urgent = desk.redeem(&urgent).order;
    let at = japan(0, 11, 0);
    let before = Moment(at.0 - 1);
    let (pass, rows) = replay(&desk.snapshot(), before, [machine("near", before, false)]);
    assert_eq!(pass.placed, [(urgent, 1, id("near"))]);
    assert_eq!(after(&rows, batch).state.state, waits_until(at));
    for (held, chosen) in [(true, "far"), (false, "near")] {
        let machines = [machine("near", at, held), machine("far", at, !held)];
        let (pass, _) = replay(&only_batch, at, machines);
        assert_eq!(pass.placed, [(batch, 1, id(chosen))]);
    }
}

#[test]
fn options_that_are_not_proved_start_nothing() {
    let now = JobOptions {
        start: Start::Now,
        ..JobOptions::of_kind(BATCH)
    };
    let (mut desk, own) = Desk::with_card("own", &now);
    let mut snapshot = desk.snapshot();
    let options = |key: &RowKey, order: Id| {
        key.table == window::OPTIONS && key.key.starts_with(&order.to_stored())
    };
    let index = snapshot
        .iter()
        .position(|(key, _)| options(key, own))
        .unwrap();
    let (key, real) = snapshot.swap_remove(index);
    let other = desk.job("other", &now).order;
    let (_, wrong) = desk
        .snapshot()
        .into_iter()
        .find(|(key, _)| options(key, other))
        .unwrap();
    let bad = Row {
        body: core_pack_api::rows::form::encode(&"not options").unwrap(),
        ..real.clone()
    };
    for at in [japan(0, 10, 45), japan(0, 11, 0)] {
        let placed = |row: Option<Row>| {
            let mut rows = snapshot.clone();
            if let Some(row) = row {
                rows.push((key.clone(), row));
            }
            replay(&rows, at, [machine("near", at, false)])
        };
        for row in [None, Some(real.clone())] {
            assert_eq!(placed(row).0.placed, [(own, 1, id("near"))]);
        }
        for row in [&wrong, &bad] {
            let (pass, rows) = placed(Some(row.clone()));
            assert!(pass.placed.is_empty());
            assert_eq!(reasons(&rows, own), [(words::INVALID_BINDING, None)]);
        }
    }
}

#[test]
fn a_named_storage_is_one_the_machine_itself_shows() {
    let mut desk = Desk::open();
    desk.at(japan(0, 10, 30));
    let cases = [
        (Storage::Mount(id("ours")), true),
        (Storage::Role(Name::new("scratch")), true),
        (Storage::Role(Name::new("fast")), false),
        (Storage::Mount(id("theirs")), false),
        (Storage::Role(Name::new("archive")), false),
    ];
    let jobs = cases.map(|(storage, expected)| {
        let options = JobOptions {
            storage: Some(storage),
            ..JobOptions::of_kind(BATCH)
        };
        let job = desk.ticket(&format!("job {:?}", options.storage), true);
        desk.authorize(&job, Some(&options));
        (desk.redeem(&job).order, expected)
    });
    let at = japan(0, 11, 0);
    let mut near = machine("near", at, true);
    near.reports = true;
    for (disk, (mount, role, lane)) in near.report.places.iter_mut().zip([
        ("ours", "scratch", place()),
        ("theirs", "archive", elsewhere()),
    ]) {
        disk.mount.id = id(mount);
        disk.mount.role = Name::new(role);
        disk.mount.lane = lane;
        disk.mount.volume = id("volume");
        disk.state = gpu::fleet::snapshot::State::Unsupported;
    }
    let (_, rows) = replay(&desk.snapshot(), at, [near, machine("far", at, true)]);
    for (order, expected) in jobs {
        let blocked = reasons(&rows, order);
        let missing = |name| blocked.contains(&(words::STORAGE_ABSENT, Some(id(name))));
        assert!(missing("far"));
        assert_eq!(!missing("near"), expected, "{blocked:?}");
    }
}
