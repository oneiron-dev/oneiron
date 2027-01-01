//! A rented card over its lifetime, including the provider's bill and the files read home.
use crate::laboratory::{Backend, RATE, Scope, bytes, card, end, every, id, named, offer_for};
use crate::rentals::{Cash, account};
use crate::seats::{Seats, elsewhere, place};
use core_grant::Reach;
use core_pack_api::ActContext;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use host_node::native_job::attempt_key_for;
use host_node::rental::{self, Admitted, Attempt, Counted, Ledger, Rent};
use pack_budget_presets::verbs::LIMITS_READ;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::fleet::boxes::{EVIDENCE_TAG, Evidence, HISTORY, Loss, Operation};
use pack_gpu_jobs::forms::all_in::{self, Ask, Offer, Up};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, verbs, words};
use proofs_host::{LetIn, decode};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;
const RUN: u64 = 30 * MINUTE;
const MAXIMUM: u64 = RATE * RUN / SECOND;
const PLENTY: u64 = 4 * MAXIMUM;
/// The time between two passes: no offer of a machine grows old in it.
const STEP: u64 = 20 * SECOND;

const PROVIDER: Name = Name::new("rent-co");
const VERDICT: &str = "verdict.txt";
const LOG: &str = "train.log";
const CHECKPOINT: &str = "checkpoint.bin";

struct Shown {
    run: Id,
    state: RentState,
    from: Moment,
    until: Option<Moment>,
}

#[derive(Default)]
struct Far {
    calls: Vec<(&'static str, Option<Id>)>,
    boxes: BTreeMap<Id, Shown>,
}

impl Far {
    fn downs(&self, box_id: Id) -> usize {
        let down = ("down", Some(box_id));
        self.calls.iter().filter(|call| **call == down).count()
    }

    fn bill(&self, box_id: Id) -> u64 {
        let own = &self.boxes[&box_id];
        let until = own.until.expect("the box is over");
        RATE * (until.0 - own.from.0).div_ceil(SECOND)
    }
}

#[derive(Clone)]
struct Provider {
    far: Arc<Mutex<Far>>,
    scope: Scope,
    home: Id,
}

impl Provider {
    fn ends(&self, box_id: Id, shown: RentState, at: Moment) {
        let mut far = self.far.lock().unwrap();
        let own = far.boxes.get_mut(&box_id).expect("a box it made");
        own.state = shown;
        own.until.get_or_insert(at);
        let mut known = self.scope.known();
        known.payloads.retain(|(run, _), _| *run != own.run);
        known.home = Some(self.home);
    }

    fn shows(&self, box_id: Id) -> Vec<u8> {
        let far = self.far.lock().unwrap();
        let Some(own) = far.boxes.get(&box_id) else {
            return bytes(&RentState::NotThere);
        };
        let mut told = bytes(&own.state);
        if let (RentState::TakenAway, Some(at)) = (&own.state, own.until) {
            let incarnation = "run-1".to_string();
            let taken = Operation {
                at,
                loss: Loss::Preemption,
                incarnation: Some(incarnation.clone()),
            };
            let seen = Evidence {
                incarnation,
                operations: vec![taken],
            };
            told.extend([EVIDENCE_TAG, &bytes(&seen)].concat());
        }
        told
    }
}

impl Backend for Provider {
    fn answer(&self, op: &str, cx: &ActContext, args: &[u8]) -> Result<Vec<u8>, Refusal> {
        let called = |op, box_id| self.far.lock().unwrap().calls.push((op, box_id));
        let output = match op {
            "quote" => {
                called("quote", None);
                let ask: Ask = all_in::decode(args).expect("a box of a claim is quoted all in");
                all_in::encode(&offered(ask, cx.at))
            }
            "up" => {
                let up: Up = all_in::decode(args).expect("a box of a claim is made by its offer");
                called("up", Some(up.key));
                let made = Shown {
                    run: up.offer.ask.job,
                    state: RentState::Asked,
                    from: cx.at,
                    until: None,
                };
                self.far.lock().unwrap().boxes.insert(up.key, made);
                bytes(&RentState::Asked)
            }
            "down" => {
                let box_id = decode::<RentDown>(args).key;
                called("down", Some(box_id));
                let gone = RentState::Gone { billed_ms: None };
                self.ends(box_id, gone.clone(), cx.at);
                bytes(&gone)
            }
            "box" => {
                let box_id = decode::<RentLookUp>(args).key;
                called("look_up", Some(box_id));
                self.shows(box_id)
            }
            other => panic!("unexpected rental operation {other}"),
        };
        Ok(output)
    }
}

fn offered(ask: Ask, now: Moment) -> Offer {
    Offer {
        pack: PROVIDER,
        ..offer_for(ask, now)
    }
}

struct Project {
    s: Seats,
    home: Id,
    cash: Cash,
    provider: Provider,
}

impl Project {
    fn open(cap: u64) -> Project {
        let mut s = Seats::open();
        let home = s.v.this_machine().id;
        let mut cash = Cash::open(&mut s.v, PROVIDER, PLENTY as i64);
        let rents = [verbs::BOX_QUOTE, verbs::BOX_RENT];
        let reads = [HISTORY, verbs::OUTPUT_READ, LIMITS_READ, powers::BILLING];
        let lead = Holder::person(s.lead.person);
        s.may(lead, &[&rents[..], &reads].concat());
        let carrier = Holder::person(s.carrier.person);
        let pays = BTreeMap::from([(cash.line.0, PLENTY)]);
        s.v.give_with_line_maxima(carrier, None, &rents, Reach::At(place()), pays);

        let provider = Provider {
            far: Arc::default(),
            scope: s.scope.clone(),
            home,
        };
        let (rent, body) = named(
            PROVIDER,
            provider.clone(),
            &["quote", "up", "down", "box"],
            &[],
        );
        let budget = pack_budget_presets::declaration();
        s.v.build =
            s.v.build
                .clone()
                .with_pack(budget.clone(), pack_budget_presets::body())
                .with_pack(rent.clone(), body);
        s.v.reopen();
        for pack in [budget, rent] {
            s.v.install(&pack);
        }
        cash.accounts(&mut s.v, &[account()]);
        for key in [keys::LOOP_PLACE_EVERY, keys::LOOP_SERVE_EVERY] {
            s.v.put_setting(key, every(SECOND / 2));
        }
        s.v.put_setting(keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(60));
        let busy = card("gpu0", Some(id("other work")));
        s.scope.tell(home, |facts| facts.devices = vec![busy]);
        cash.sign(&mut s.v, cap);
        Self {
            s,
            home,
            cash,
            provider,
        }
    }

    fn goes_by(&mut self, ms: u64) {
        for _ in 0..ms.div_ceil(STEP) {
            self.s.v.tick_after(STEP);
        }
    }

    fn until<T>(&mut self, what: &str, there: impl Fn(&mut Project) -> Option<T>) -> T {
        for _ in 0..30 {
            if let Some(found) = there(self) {
                return found;
            }
            self.goes_by(STEP);
        }
        panic!("{what} did not come")
    }

    fn far(&self) -> MutexGuard<'_, Far> {
        self.provider.far.lock().unwrap()
    }

    fn ordered(&mut self, tag: &str) -> BoundOrder {
        let s = &mut self.s;
        let (lead, grant, now) = (s.lead, s.grant, s.v.now());
        let mut job = s.job_with(lead, grant, tag, false, |pin| {
            pin.outputs = [VERDICT, LOG, CHECKPOINT].map(String::from).to_vec();
            pin.retry_safe = true;
            pin.request.devices = vec![crate::laboratory::exclusive_gpu(16_000)];
        });
        let ticket = &mut job.ticket;
        ticket.deadline = Moment(now + 4 * RUN);
        ticket.unit = UNIT_OF_PAYER.to_string();
        ticket.budget = PLENTY;
        ticket.order.wait = Wait::Until(Moment(now + RUN));
        ticket.order.cutoff_ms = Some(RUN);
        ticket.order.rent_from = Some(self.cash.line.0);
        s.authorize(lead, &job);
        let order = s.redeemed(&job).0;
        s.call(lead, verbs::ORDER_BOUND, &OrderRef { order })
    }

    fn proposed(&mut self, bound: &BoundOrder, n: u16) {
        let key = ClaimRow::key(bound.order.order, n);
        self.until("the proposal of a box", |own| {
            let view = own.s.v.host().gate().store_snapshot();
            let claim: ClaimRow = view.get(&key)?.read_in_form().ok()?;
            (claim.state == ClaimState::Proposed).then_some(())
        })
    }

    fn admit(&mut self, bound: &BoundOrder, n: u16, offer: &Offer) -> Admitted {
        let prove = self.s.v.signer(self.s.carrier.key);
        rental::admit(self.s.v.host(), bound, n, offer, &prove)
    }

    fn rented(&mut self, bound: &BoundOrder, n: u16) -> (Offer, Attempt) {
        self.proposed(bound, n);
        let args = self.cash.request(bound.order.order, n);
        let prove = self.s.v.signer(self.s.carrier.key);
        let offer =
            rental::quote(self.s.v.host(), bound, &args, &prove).expect("an offer for a box");
        match self.admit(bound, n, &offer) {
            Admitted::Claimed(attempt) => (offer, attempt),
            other => panic!("the box takes the attempt: {other:?}"),
        }
    }

    fn shown_up(&mut self, rent: &Attempt) -> Id {
        let machine = id(&format!("the machine of {}", rent.box_id.to_hex()));
        let up = RentState::Up {
            resource: format!("box of {}", rent.key.to_hex()),
            rate: RATE,
            machine: Some(machine),
        };
        let from = Moment(self.s.v.now());
        let mut far = self.far();
        let own = far
            .boxes
            .get_mut(&rent.box_id)
            .expect("the box is asked for");
        (own.state, own.from) = (up, from);
        machine
    }

    fn first_step(&mut self, rent: &Attempt) -> Id {
        let machine = self.runs(rent);
        self.s.scope.writes(rent.key, LOG, b"step 1\n");
        self.goes_by(2 * STEP);
        machine
    }

    fn runs(&mut self, rent: &Attempt) -> Id {
        let machine = self.shown_up(rent);
        let scope = &self.s.scope;
        scope.tell(machine, |facts| facts.devices = vec![card("gpu0", None)]);
        scope.known().home = Some(machine);
        self.until("the launch on the box", |own| {
            let launched = own.s.scope.asked("launch", machine);
            launched.contains(&rent.key).then_some(())
        });
        machine
    }

    fn ends_well(&mut self, machine: Id, rent: &Attempt, files: [&[u8]; 3]) {
        let [verdict, log, checkpoint] = files;
        let files = [(VERDICT, verdict), (LOG, log), (CHECKPOINT, checkpoint)];
        let exited = end(words::EXITED, Some(0), MINUTE);
        self.s.scope.ended(machine, rent.key, exited, &files);
    }

    fn complete(&mut self, rent: &Attempt) {
        let machine = self.runs(rent);
        self.ends_well(machine, rent, [b"0.7", b"step 1", b"after step 1"]);
        self.taken_down(rent);
    }

    fn taken_down(&mut self, rent: &Attempt) {
        self.until("the call that takes the box down", |own| {
            (own.far().downs(rent.box_id) > 0).then_some(())
        });
    }

    fn tail(&mut self, order: Id, n: u16, name: &str, from: u64) -> (Option<Name>, String) {
        let lead = self.s.lead;
        let ask = |name, from, len| OutputAsk {
            order,
            n,
            name,
            from,
            len,
        };
        let listed: OutputsSeen = self.s.call(lead, verbs::OUTPUT_READ, &ask(None, 0, 0));
        let mut listed = listed.outputs.into_iter();
        let row = listed.find(|(m, own, _)| (*m, own.as_str()) == (n, name));
        let row = row.expect("the output is home").2;
        let ask = ask(Some(name.into()), from, row.bytes - from);
        let read: OutputsSeen = self.s.call(lead, verbs::OUTPUT_READ, &ask);
        (row.refused, String::from_utf8(read.bytes).unwrap())
    }

    fn ledger_of(&mut self, who: LetIn, at: Place) -> Result<Ledger, Refusal> {
        let prove = self.s.v.signer(who.key);
        rental::ledger(self.s.v.host(), at, &prove)
    }

    fn ledger(&mut self) -> Ledger {
        let read = self.ledger_of(self.s.lead, place());
        read.expect("the lead reads his project's rents")
    }

    fn rent(&mut self, rent: &Attempt) -> Rent {
        let mut rents = self.ledger().rents.into_iter();
        let own = rents.find(|own| own.box_id == rent.box_id);
        own.expect("the ledger shows the rent")
    }

    fn ending(&mut self, rent: &Attempt) -> (Loss, Name) {
        let end = self.rent(rent).end.expect("the ledger shows the end");
        (end.by, end.why)
    }

    fn settled(&mut self, rent: &Attempt, billed: Option<u64>) -> Option<u64> {
        rental::settle(self.s.v.host(), rent.box_id, billed).expect("a bill inside the maximum")
    }
}

fn so_far(text: &str) -> (Option<Name>, String) {
    (Some(words::ATTEMPT_OPEN), text.into())
}

#[test]
fn a_rent_runs_its_order_the_tail_is_read_while_it_runs_and_the_ledger_shows_reserved_and_spent() {
    let mut project = Project::open(2 * MAXIMUM);
    let bound = project.ordered("a whole run");
    let order = bound.order.order;
    let (offer, rent) = project.rented(&bound, 1);
    let stands = project.rent(&rent);
    let start = Some(Moment(project.s.v.now()));
    assert_eq!((stands.start, stands.offer), (start, Some(offer)));
    let money = (stands.reserved, stands.spent, stands.end);
    assert_eq!(money, (MAXIMUM, None, None));

    let machine = project.first_step(&rent);
    assert_eq!(project.tail(order, 1, LOG, 0), so_far("step 1\n"));
    project.s.scope.writes(rent.key, LOG, b"step 1\nstep 2\n");
    project
        .s
        .scope
        .writes(rent.key, CHECKPOINT, b"after step 2");
    project.goes_by(2 * STEP);
    assert_eq!(project.tail(order, 1, LOG, 7), so_far("step 2\n"));
    assert_eq!(
        project.tail(order, 1, CHECKPOINT, 0),
        so_far("after step 2")
    );
    let state = project.s.seen(order).state.state;
    assert_eq!(state, OrderState::Placed { n: 1 }, "it still runs");
    assert_eq!(project.far().downs(rent.box_id), 0);

    // Its files go with the box: what is read after the box is down was home before.
    let log = "step 1\nstep 2\nstep 3\n";
    project.ends_well(machine, &rent, [b"0.7", log.as_bytes(), b"after step 3"]);
    project.taken_down(&rent);
    for (name, text) in [(VERDICT, "0.7"), (LOG, log), (CHECKPOINT, "after step 3")] {
        assert_eq!(project.tail(order, 1, name, 0), (None, text.into()));
    }
    assert_eq!(project.s.seen(order).state.state, OrderState::Done);
    assert_eq!(project.ending(&rent), (Loss::OurSweep, words::EXITED));

    let bill = project.far().bill(rent.box_id);
    assert!(0 < bill && bill < MAXIMUM, "{bill}");
    assert_eq!(project.settled(&rent, Some(bill)), Some(bill));
    project.goes_by(5 * MINUTE);
    let ledger = project.ledger();
    let [settled] = ledger.rents.as_slice() else {
        panic!("{ledger:?}")
    };
    assert_eq!((settled.reserved, settled.spent), (MAXIMUM, Some(bill)));
    let [line] = ledger.counted.as_slice() else {
        panic!("{ledger:?}")
    };
    assert_eq!((line.sum, line.left), (bill, Some(2 * MAXIMUM - bill)));
    assert_eq!(project.far().downs(rent.box_id), 1);
}

#[test]
fn a_card_unused_for_the_settings_time_is_taken_down_and_the_end_says_why() {
    const UNUSED: u64 = 5 * MINUTE;
    let expires = |project: &mut Project, rent: &Attempt, why| {
        project.goes_by(UNUSED - MINUTE);
        assert_eq!(project.far().downs(rent.box_id), 0);
        project.goes_by(2 * MINUTE);
        assert_eq!(project.far().downs(rent.box_id), 1);
        assert_eq!(project.ending(rent), (Loss::OurSweep, why));
    };
    let mut project = Project::open(PLENTY);
    project
        .s
        .v
        .put_setting(keys::RENT_KEEP_OUTPUT_MS, Value::Int(UNUSED as i64));

    let bound = project.ordered("nothing runs there");
    let rent = project.rented(&bound, 1).1;
    project.shown_up(&rent);
    expires(&mut project, &rent, words::NEVER_STARTED);

    let next = project.rented(&bound, 1).1;
    project.complete(&next);
    assert_eq!(
        project.ending(&rent),
        (Loss::OurSweep, words::NEVER_STARTED)
    );
    assert_eq!(project.ending(&next), (Loss::OurSweep, words::EXITED));
    assert_eq!(project.ledger().counted[0].sum, 2 * MAXIMUM);
    let bill = project.far().bill(rent.box_id);
    assert_eq!(project.settled(&rent, Some(bill)), Some(bill));
    assert_eq!(project.ledger().counted[0].sum, MAXIMUM + bill);

    let bound = project.ordered("leaves nothing");
    let rent = project.rented(&bound, 1).1;
    let machine = project.runs(&rent);
    let failed = end(words::EXITED, Some(1), STEP);
    project.s.scope.ended(machine, rent.key, failed, &[]);
    expires(&mut project, &rent, words::EXITED);
}

#[test]
fn a_box_the_provider_takes_away_keeps_what_was_read_home_and_the_order_may_be_placed_again() {
    let mut project = Project::open(PLENTY);
    let once = [("count", 1), ("first_ms", 0)];
    let once = once.map(|(field, n)| (field.to_string(), Value::Int(n)));
    let once = (words::LOST.to_string(), Value::Map(once.into()));
    project
        .s
        .v
        .put_setting(keys::RETRY, Value::Map([once].into()));
    let bound = project.ordered("taken away");
    let order = bound.order.order;
    let taken = project.rented(&bound, 1).1;
    project.first_step(&taken);

    let now = Moment(project.s.v.now());
    project
        .provider
        .ends(taken.box_id, RentState::TakenAway, now);
    let cause = project.until("the word that the attempt is lost", |own| {
        let (_, first) = own.s.seen(order).attempts.remove(0);
        first.end.map(|end| end.cause)
    });
    assert_eq!(cause, words::LOST);
    assert_eq!(project.ending(&taken), (Loss::Preemption, words::LOST));
    assert_eq!(project.tail(order, 1, LOG, 0), so_far("step 1\n"));

    let again = project.rented(&bound, 2).1;
    assert_eq!(again.key, attempt_key_for(order, 2));
    project.runs(&again);
    let state = project.s.seen(order).state.state;
    assert_eq!(state, OrderState::Placed { n: 2 });
    assert_eq!(project.tail(order, 1, LOG, 0), so_far("step 1\n"));
}

#[test]
fn a_rent_over_the_limit_is_refused_before_any_call_to_the_provider() {
    let mut project = Project::open(MAXIMUM - 1);
    let bound = project.ordered("too dear");
    // The offer is already in hand, so even a quote request would count as a provider call.
    let in_hand = |project: &mut Project| {
        project.proposed(&bound, 1);
        let ask = Ask {
            rent: RentQuoteAsk {
                account: account(),
                request: bound.order.row.request.clone(),
                class: String::new(),
                region: String::new(),
            },
            order: bound.order.order,
            count: 1,
            span: RUN,
            currency: UNIT_OF_PAYER,
            limit: bound.ticket.deadline,
            scope: bound.ticket.ticket,
            job: attempt_key_for(bound.order.order, 1),
            candidates: Vec::new(),
        };
        offered(ask, Moment(project.s.v.now()))
    };
    let offer = in_hand(&mut project);
    let Admitted::Held { why, .. } = project.admit(&bound, 1, &offer) else {
        panic!("the rent is refused")
    };
    assert_eq!(why.word, words::RENTED_CAP_REACHED);
    for sum in [MAXIMUM, MAXIMUM - 1] {
        assert!(why.why.contains(&format!(" {sum} ")), "{why}");
    }
    project.goes_by(2 * STEP);
    assert_eq!(project.far().calls, []);
    assert_eq!(project.ledger(), Ledger::default());

    project.cash.sign(&mut project.s.v, MAXIMUM);
    let offer = in_hand(&mut project);
    let Admitted::Claimed(rent) = project.admit(&bound, 1, &offer) else {
        panic!("the box takes the attempt")
    };
    assert_eq!(project.far().calls, [("up", Some(rent.box_id))]);
}

#[test]
fn a_box_that_stops_answering_is_taken_down_by_the_providers_call_and_nothing_is_spent_after() {
    const WAIT: u64 = 10 * MINUTE;
    let mut project = Project::open(PLENTY);
    project
        .s
        .v
        .put_setting(keys::WRITE_OFF_WAIT_MS, Value::Int(WAIT as i64));
    let bound = project.ordered("stops answering");
    let order = bound.order.order;
    let rent = project.rented(&bound, 1).1;
    project.first_step(&rent);

    // Its provider shows it up as before.
    project.s.scope.known().home = Some(project.home);
    project.goes_by(WAIT);
    assert_eq!(project.far().downs(rent.box_id), 0);
    project.goes_by(3 * MINUTE);
    assert_eq!(project.far().downs(rent.box_id), 1);
    let lost = OrderState::GivenUp { why: words::LOST };
    assert_eq!(project.s.seen(order).state.state, lost);
    assert_eq!(project.ending(&rent), (Loss::OurSweep, words::LOST));
    assert_eq!(project.tail(order, 1, LOG, 0), so_far("step 1\n"));

    let bill = project.far().bill(rent.box_id);
    assert_eq!(project.settled(&rent, Some(bill)), Some(bill));
    let calls = project.far().calls.clone();
    let ledger = project.ledger();
    project.goes_by(10 * MINUTE);
    assert_eq!(project.far().calls, calls);
    assert_eq!(project.ledger(), ledger);
    assert_eq!(ledger.counted[0].sum, bill);
}

#[test]
fn one_read_shows_a_projects_rents_and_their_sum_against_the_limit() {
    let cap = 3 * MAXIMUM;
    let mut project = Project::open(cap);
    let first = project.ordered("the first one");
    let (offer, over) = project.rented(&first, 1);
    project.complete(&over);
    // Its provider tells no bill: the whole maximum is spent, once.
    assert_eq!(project.settled(&over, None), Some(MAXIMUM));
    assert_eq!(project.settled(&over, Some(1)), Some(MAXIMUM));
    let second = project.ordered("the second one");
    let (next, stands) = project.rented(&second, 1);

    let ledger = project.ledger();
    let [paid, active] = ledger.rents.as_slice() else {
        panic!("{ledger:?}")
    };
    assert_eq!(paid.box_id, over.box_id);
    assert_eq!(paid.offer, Some(offer));
    assert_eq!(paid.end.as_ref().unwrap().why, words::EXITED);
    assert_eq!((paid.reserved, paid.spent), (MAXIMUM, Some(MAXIMUM)));
    assert_eq!(active.box_id, stands.box_id);
    assert_eq!(active.offer, Some(next));
    assert!(active.end.is_none());
    assert_eq!((active.reserved, active.spent), (MAXIMUM, None));
    let counted = Counted {
        provider: PROVIDER,
        account: account(),
        line: project.cash.line.0,
        sum: 2 * MAXIMUM,
        limit: Some(cap),
        left: Some(cap - 2 * MAXIMUM),
    };
    assert_eq!(ledger.counted, [counted]);

    let (lead, carrier) = (project.s.lead, project.s.carrier);
    assert!(project.ledger_of(carrier, place()).is_err());
    let reads = [HISTORY, LIMITS_READ, powers::BILLING];
    let holder = Holder::person(lead.person);
    project
        .s
        .v
        .give(holder, None, &reads, Reach::At(elsewhere()));
    let another = project.ledger_of(lead, elsewhere());
    assert_eq!(another.unwrap(), Ledger::default());
}
