//! The whole life of a rented card for one project, from its rent to its end: the placing and the serving loop, the Gate
//! with its meter and the signed limits, and this machine as the issuer of the line that pays. The provider is a
//! stand-in that counts every call it gets, and the machine a box is, one that keeps its files in memory: no account, no
//! cash, no card and no network. Who rents is a person each time: the ticket's carrier proves the rent with his key.

#[path = "../../../../packs/pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;
#[path = "../../../../packs/pack-gpu-jobs/tests/laboratory/seats.rs"]
#[allow(dead_code)]
mod seats;

use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_node::native_job::attempt_key_for;
use host_node::rental::{self, Admitted, Attempt, Counted, Ledger, Rent};
use laboratory::{RATE, Scope, bytes, card, end, id, offer_for};
use pack_budget_presets::policy;
use pack_budget_presets::verbs::{LIMITS_CHANGE, LIMITS_READ};
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::fleet::boxes::{EVIDENCE_TAG, Evidence, HISTORY, Loss, Operation};
use pack_gpu_jobs::forms::all_in::{self, Ask, Offer, Up};
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{keys, ports, verbs, words};
use proofs_host::{LetIn, LineId, Unit, UnitClass, decode, done};
use seats::{Seats, elsewhere, place};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;
/// The most a run takes, and the most a box for it may bill.
const RUN: u64 = 30 * MINUTE;
const MAXIMUM: u64 = RATE * RUN / SECOND;
/// More than every rent of a test comes to.
const PLENTY: u64 = 4 * MAXIMUM;
/// The time between two passes: no offer of a machine grows old in it.
const STEP: u64 = 20 * SECOND;

const PROVIDER: Name = Name::new("rent-co");
const VERDICT: &str = "verdict.txt";
const LOG: &str = "train.log";
const CHECKPOINT: &str = "checkpoint.bin";

fn account() -> Id {
    id("the account")
}

// ---- the provider ----

/// A box as its provider knows it: the key of the run it is for, what is shown of it, and between which moments it bills.
struct Shown {
    run: Id,
    state: RentState,
    from: Moment,
    until: Option<Moment>,
}

/// Every call the provider got, with the box it named, and every box it made.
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

    /// What the provider bills for a box that is over, by the second.
    fn bill(&self, box_id: Id) -> u64 {
        let own = &self.boxes[&box_id];
        let until = own.until.expect("the box is over");
        RATE * (until.0 - own.from.0).div_ceil(SECOND)
    }
}

/// The one filler of the port `gpu.rent` here.
#[derive(Clone)]
struct Provider {
    declared: Declaration,
    far: Arc<Mutex<Far>>,
    scope: Scope,
    home: Id,
}

impl Provider {
    fn new(scope: Scope, home: Id) -> Provider {
        let entry = |last: &str| Name::parse(&format!("{PROVIDER}.{last}")).unwrap();
        let rows = [entry("rows")];
        let read = |last: &str, operation: Name, ask: Name, told: Name| {
            VerbDecl::read(entry(last), ask, told).filling(ports::RENT, operation)
        };
        let write = |last: &str, operation: Name, ask: Name| {
            let (class, undo) = (REVERSIBLE_WORK, Undo::Unstated);
            VerbDecl::write(entry(last), ask, form::RENT_STATE, class, undo, &rows)
                .filling(ports::RENT, operation)
        };
        let mut declared = Declaration::new(PROVIDER, Version::new(0, 1, 0));
        declared.body = BodyForm::Compiled;
        declared.effects = vec![EffectDecl {
            name: entry("rows"),
            guarded: false,
        }];
        let (ask, seen) = (form::RENT_QUOTE_ASK, form::RENT_LOOK_UP);
        declared.verbs = vec![
            read("quote", ports::RENT_QUOTE, ask, form::RENT_TERMS),
            read("look_up", ports::RENT_LOOK_UP, seen, form::RENT_STATE),
            write("up", ports::RENT_UP, form::RENT_UP),
            write("down", ports::RENT_DOWN, form::RENT_DOWN),
        ];
        declared.ports_filled = vec![ports::RENT];
        let powers = declared.verbs.iter().map(|verb| verb.power.clone());
        declared.grant_asked.powers = powers.collect();
        Provider {
            declared,
            far: Arc::default(),
            scope,
            home,
        }
    }

    /// The box is over and is shown so. What lay on it went with it, and its machine tells nothing more.
    fn ends(&self, box_id: Id, shown: RentState, at: Moment) {
        let mut far = self.far.lock().unwrap();
        let own = far.boxes.get_mut(&box_id).expect("a box it made");
        own.state = shown;
        own.until.get_or_insert(at);
        let mut known = self.scope.known();
        known.payloads.retain(|(run, _), _| *run != own.run);
        known.home = Some(self.home);
    }

    /// What a look-up answers. The provider dates a box it took away.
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

impl CompiledBody for Provider {
    fn pin(&self) -> Pin {
        self.declared.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let called = |op, box_id| self.far.lock().unwrap().calls.push((op, box_id));
        let output = match name.as_str().rsplit('.').next().unwrap() {
            "quote" => {
                called("quote", None);
                let ask: Ask = all_in::decode(&args).expect("a box of a claim is quoted all in");
                all_in::encode(&offered(ask, cx.at))
            }
            "up" => {
                let up: Up = all_in::decode(&args).expect("a box of a claim is made by its offer");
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
                let box_id = decode::<RentDown>(&args).key;
                called("down", Some(box_id));
                let gone = RentState::Gone { billed_ms: None };
                self.ends(box_id, gone.clone(), cx.at);
                bytes(&gone)
            }
            _ => {
                let box_id = decode::<RentLookUp>(&args).key;
                called("look_up", Some(box_id));
                self.shows(box_id)
            }
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The provider's offer for one box: its whole run at one price, until the lead's job is over.
fn offered(ask: Ask, now: Moment) -> Offer {
    Offer {
        pack: PROVIDER,
        ..offer_for(ask, now)
    }
}

// ---- the project ----

/// A project at its place. Its home has one card, which other work holds, so an order that may rent finds none. One
/// line pays, under the limit the Owner signed.
struct Project {
    s: Seats,
    home: Id,
    cash: LineId,
    provider: Provider,
    signed: Vec<Id>,
}

impl Project {
    fn open(cap: u64) -> Project {
        let mut s = Seats::open();
        let (home, owner) = (s.v.this_machine().id, s.v.owner_person());
        let unit = Unit::new(UnitClass::Cash, UNIT_OF_PAYER);
        let cash = s.v.open_line_with_cap(owner, unit, place(), PLENTY as i64);
        let rents = [verbs::BOX_QUOTE, verbs::BOX_RENT];
        let reads = [HISTORY, verbs::OUTPUT_READ, LIMITS_READ, powers::BILLING];
        let lead = Holder::person(s.lead.person);
        s.may(lead, &[&rents[..], &reads].concat());
        let carrier = Holder::person(s.carrier.person);
        let pays = BTreeMap::from([(cash.0, PLENTY)]);
        s.v.give_with_line_maxima(carrier, None, &rents, Reach::At(place()), pays);

        let provider = Provider::new(s.scope.clone(), home);
        let budget = pack_budget_presets::declaration();
        let added = [budget.clone(), provider.declared.clone()];
        let build = s.v.build.clone();
        s.v.build = build
            .with_pack(budget, pack_budget_presets::body())
            .with_pack(provider.declared.clone(), provider.clone());
        s.v.reopen();
        for pack in &added {
            s.v.install(pack);
        }
        let every = Trigger::Every {
            period_ms: SECOND / 2,
            first: None,
        };
        let named = format!("{PROVIDER}/{}", account().to_hex());
        let line = Value::List(vec![Value::Text(cash.0.to_hex())]);
        let accounts = Value::Map(BTreeMap::from([(named, line)]));
        for (key, value) in [
            (keys::LOOP_PLACE_EVERY, every.to_value()),
            (keys::LOOP_SERVE_EVERY, every.to_value()),
            (keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(60)),
            (keys::RENT_ACCOUNTS, accounts),
        ] {
            s.v.put_setting(key, value);
        }
        let busy = card("gpu0", Some(id("other work")));
        s.scope.tell(home, |facts| facts.devices = vec![busy]);
        let mut project = Project {
            s,
            home,
            cash,
            provider,
            signed: Vec::new(),
        };
        project.signs(cap);
        project
    }

    /// The Owner signs how much this provider may take of the line for the project, in the place of what he signed last.
    fn signs(&mut self, cap: u64) {
        let owner = self.s.v.owner_person().0;
        let line = policy::LineKey {
            provider: PROVIDER.to_string(),
            payer: owner,
            class: policy::Class::Cash,
            unit: UNIT_OF_PAYER,
        };
        let limit = policy::Limit {
            scope: policy::Scope {
                line,
                place: place(),
                account: None,
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: Vec::new(),
            owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: Moment(u64::MAX / 4),
            zone: "UTC".into(),
            windows: Vec::new(),
            cap,
            max_price: None,
            slots: None,
            permission: id("the Owner's word"),
        };
        let change = policy::Change {
            source: "rented cards".into(),
            place: place(),
            revision: self.signed.len() as u64 + 1,
            replaces: self.signed.last().copied(),
            words: format!("up to {cap} for rented cards"),
            spoken_at: Moment(self.s.v.now()),
            limits: vec![limit],
        };
        let signed = self.s.v.owner_answer(LIMITS_CHANGE, &change, place());
        self.signed.push(done(signed, &LIMITS_CHANGE).1.call.0);
    }

    fn set(&mut self, key: Name, value: Value) {
        self.s.v.put_setting(key, value);
    }

    /// So much time, with a pass of both loops at each step.
    fn goes_by(&mut self, ms: u64) {
        for _ in 0..ms.div_ceil(STEP) {
            self.s.v.tick_after(STEP);
        }
    }

    /// The passes until `there` finds something.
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

    /// An order of the lead's for one card, which the carrier placed and which may rent. Its run is safe to repeat.
    fn ordered(&mut self, tag: &str) -> BoundOrder {
        let s = &mut self.s;
        let (lead, grant, now) = (s.lead, s.grant, s.v.now());
        let mut job = s.job_with(lead, grant, tag, false, |pin| {
            pin.outputs = [VERDICT, LOG, CHECKPOINT].map(String::from).to_vec();
            pin.retry_safe = true;
            pin.request.devices = vec![DeviceClaim {
                kind: Name::new("gpu"),
                count: 1,
                memory_mib: 16_000,
                features: Vec::new(),
                sharing: Sharing::Exclusive,
            }];
        });
        let ticket = &mut job.ticket;
        ticket.deadline = Moment(now + 4 * RUN);
        ticket.unit = UNIT_OF_PAYER.to_string();
        ticket.budget = PLENTY;
        ticket.order.wait = Wait::Until(Moment(now + RUN));
        ticket.order.cutoff_ms = Some(RUN);
        ticket.order.rent_from = Some(self.cash.0);
        s.authorize(lead, &job);
        let order = s.redeemed(&job).0;
        s.call(lead, verbs::ORDER_BOUND, &OrderRef { order })
    }

    /// The passes until a box is proposed for attempt `n`: the home was busy long enough.
    fn proposed(&mut self, bound: &BoundOrder, n: u16) {
        let key = ClaimRow::key(bound.order.order, n);
        self.until("the proposal of a box", |own| {
            let view = own.s.v.host().gate().store_snapshot();
            let claim: ClaimRow = view.get(&key)?.read_in_form().ok()?;
            (claim.state == ClaimState::Proposed).then_some(())
        })
    }

    /// The carrier takes `offer` for attempt `n`, for the lead.
    fn admit(&mut self, bound: &BoundOrder, n: u16, offer: &Offer) -> Admitted {
        let prove = self.s.v.signer(self.s.carrier.key);
        rental::admit(self.s.v.host(), bound, n, offer, &prove)
    }

    /// The carrier rents a box for attempt `n` at the provider's own offer, as soon as one is proposed.
    fn rented(&mut self, bound: &BoundOrder, n: u16) -> (Offer, Attempt) {
        self.proposed(bound, n);
        let args = RentArgs {
            order: bound.order.order,
            n,
            provider: PROVIDER,
            account: account(),
            class: String::new(),
            region: String::new(),
        };
        let prove = self.s.v.signer(self.s.carrier.key);
        let offer = rental::quote(self.s.v.host(), bound, &args, &prove);
        let offer = offer.expect("an offer for a box");
        match self.admit(bound, n, &offer) {
            Admitted::Claimed(attempt) => (offer, attempt),
            other => panic!("the box takes the attempt: {other:?}"),
        }
    }

    /// The provider shows the box up, as this machine. It has not joined yet.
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

    /// The box comes up, its machine joins with one free card, and its attempt is launched there.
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

    /// The run ends well and leaves its three files.
    fn ends_well(&mut self, machine: Id, rent: &Attempt, files: [&[u8]; 3]) {
        let [verdict, log, checkpoint] = files;
        let files = [(VERDICT, verdict), (LOG, log), (CHECKPOINT, checkpoint)];
        let exited = end(words::EXITED, Some(0), MINUTE);
        self.s.scope.ended(machine, rent.key, exited, &files);
    }

    /// The passes until the provider was asked to take the box down.
    fn taken_down(&mut self, rent: &Attempt) {
        self.until("the call that takes the box down", |own| {
            (own.far().downs(rent.box_id) > 0).then_some(())
        });
    }

    /// An output of attempt `n` from byte `from` to where it ends by now, as the lead reads it at home: the word its row
    /// stands under, and the text. The listed row says how much there is.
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

    /// The one read of the rents at a place.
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

    /// Who ended the box, and why.
    fn ending(&mut self, rent: &Attempt) -> (Loss, Name) {
        let end = self.rent(rent).end.expect("the ledger shows the end");
        (end.by, end.why)
    }

    fn settled(&mut self, rent: &Attempt, billed: Option<u64>) -> Option<u64> {
        rental::settle(self.s.v.host(), rent.box_id, billed).expect("a bill inside the maximum")
    }
}

/// What a run has written so far reads as.
fn so_far(text: &str) -> (Option<Name>, String) {
    (Some(words::ATTEMPT_OPEN), text.into())
}

/// Guards against a run whose files are seen only once its box is gone, and against money that nobody can read back.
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

    let machine = project.runs(&rent);
    let scope = project.s.scope.clone();
    scope.writes(rent.key, LOG, b"step 1\n");
    project.goes_by(2 * STEP);
    assert_eq!(project.tail(order, 1, LOG, 0), so_far("step 1\n"));
    scope.writes(rent.key, LOG, b"step 1\nstep 2\n");
    scope.writes(rent.key, CHECKPOINT, b"after step 2");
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
    let [settled] = &ledger.rents[..] else {
        panic!("one rent: {ledger:?}")
    };
    assert_eq!((settled.reserved, settled.spent), (MAXIMUM, Some(bill)));
    let [counted] = &ledger.counted[..] else {
        panic!("one line: {ledger:?}")
    };
    assert_eq!(
        (counted.sum, counted.left),
        (bill, Some(2 * MAXIMUM - bill))
    );
    assert_eq!(project.far().downs(rent.box_id), 1);
}

/// Guards against a card that is paid for and does nothing: one on which nothing ever ran, and one whose run ended without
/// what it was to leave.
#[test]
fn a_card_unused_for_the_settings_time_is_taken_down_and_the_end_says_why() {
    const UNUSED: u64 = 5 * MINUTE;
    let mut project = Project::open(PLENTY);
    project.set(keys::RENT_KEEP_OUTPUT_MS, Value::Int(UNUSED as i64));

    // The box is up, and its machine never joins.
    let bound = project.ordered("nothing runs there");
    let rent = project.rented(&bound, 1).1;
    project.shown_up(&rent);
    project.goes_by(UNUSED - MINUTE);
    assert_eq!(project.far().downs(rent.box_id), 0);
    project.goes_by(2 * MINUTE);
    assert_eq!(project.far().downs(rent.box_id), 1);
    let why = (Loss::OurSweep, words::NEVER_STARTED);
    assert_eq!(project.ending(&rent), why);
    // Its order is held up by no box that is gone: another runs it, and the first is no cheaper for that.
    let next = project.rented(&bound, 1).1;
    let machine = project.runs(&next);
    project.ends_well(machine, &next, [b"0.7", b"step 1", b"after step 1"]);
    project.taken_down(&next);
    assert_eq!(project.ending(&rent), why);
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
    project.goes_by(UNUSED - MINUTE);
    assert_eq!(project.far().downs(rent.box_id), 0);
    project.goes_by(2 * MINUTE);
    assert_eq!(project.far().downs(rent.box_id), 1);
    let why = (Loss::OurSweep, words::EXITED);
    assert_eq!(project.ending(&rent), why);
}

/// Guards against an order that hangs for ever on a box its provider took, and against a loss that takes along what was
/// already read.
#[test]
fn a_box_the_provider_takes_away_keeps_what_was_read_home_and_the_order_may_be_placed_again() {
    let mut project = Project::open(PLENTY);
    let once = [("count", 1), ("first_ms", 0)];
    let once = once.map(|(field, n)| (field.to_string(), Value::Int(n)));
    let once = (words::LOST.to_string(), Value::Map(once.into()));
    project.set(keys::RETRY, Value::Map([once].into()));
    let bound = project.ordered("taken away");
    let order = bound.order.order;
    let taken = project.rented(&bound, 1).1;
    project.runs(&taken);
    project.s.scope.writes(taken.key, LOG, b"step 1\n");
    project.goes_by(2 * STEP);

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

    // The same order, and a second box.
    let again = project.rented(&bound, 2).1;
    assert_eq!(again.key, attempt_key_for(order, 2));
    project.runs(&again);
    let state = project.s.seen(order).state.state;
    assert_eq!(state, OrderState::Placed { n: 2 });
    assert_eq!(project.tail(order, 1, LOG, 0), so_far("step 1\n"));
}

/// Guards against a rent that is found too dear only once its provider was asked. The offer is in hand, since only an
/// offer has a price: nothing is asked of the provider to refuse it.
#[test]
fn a_rent_over_the_limit_is_refused_before_any_call_to_the_provider() {
    let mut project = Project::open(MAXIMUM - 1);
    let bound = project.ordered("too dear");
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

    // What stood in its way was the limit alone.
    project.signs(MAXIMUM);
    let offer = in_hand(&mut project);
    let Admitted::Claimed(rent) = project.admit(&bound, 1, &offer) else {
        panic!("the box takes the attempt")
    };
    assert_eq!(project.far().calls, [("up", Some(rent.box_id))]);
}

/// Guards against a box that nobody reaches and that bills on.
#[test]
fn a_box_that_stops_answering_is_taken_down_by_the_providers_call_and_nothing_is_spent_after() {
    const WAIT: u64 = 10 * MINUTE;
    let mut project = Project::open(PLENTY);
    project.set(keys::WRITE_OFF_WAIT_MS, Value::Int(WAIT as i64));
    let bound = project.ordered("stops answering");
    let order = bound.order.order;
    let rent = project.rented(&bound, 1).1;
    project.runs(&rent);
    project.s.scope.writes(rent.key, LOG, b"step 1\n");
    project.goes_by(2 * STEP);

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

/// Guards against a project whose rents have to be put together by hand, and against a read that shows another's.
#[test]
fn one_read_shows_a_projects_rents_and_their_sum_against_the_limit() {
    let cap = 3 * MAXIMUM;
    let mut project = Project::open(cap);
    let first = project.ordered("the first one");
    let (offer, over) = project.rented(&first, 1);
    let machine = project.runs(&over);
    project.ends_well(machine, &over, [b"0.7", b"step 1", b"after step 1"]);
    project.taken_down(&over);
    // Its provider tells no bill: the whole maximum is spent, once.
    assert_eq!(project.settled(&over, None), Some(MAXIMUM));
    assert_eq!(project.settled(&over, Some(1)), Some(MAXIMUM));
    let second = project.ordered("the second one");
    let (next, stands) = project.rented(&second, 1);

    let ledger = project.ledger();
    let read = ledger.rents.iter().map(|rent| {
        let end = rent.end.as_ref().map(|end| end.why.clone());
        let offer = rent.offer.clone();
        (rent.box_id, offer, end, rent.reserved, rent.spent)
    });
    let read: Vec<_> = read.collect();
    let expected = [
        (
            over.box_id,
            Some(offer),
            Some(words::EXITED),
            MAXIMUM,
            Some(MAXIMUM),
        ),
        (stands.box_id, Some(next), None, MAXIMUM, None),
    ];
    assert_eq!(read, expected);
    let counted = Counted {
        provider: PROVIDER,
        account: account(),
        line: project.cash.0,
        sum: 2 * MAXIMUM,
        limit: Some(cap),
        left: Some(cap - 2 * MAXIMUM),
    };
    assert_eq!(ledger.counted, [counted]);

    // Whoever may not read the money is told of no rent, and another project shows none of these.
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
