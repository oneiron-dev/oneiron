//! A signed order can go home or rent a machine. Only the provider is allowed
//! to record a create, after the Gate has reserved the agreed price.

use crate::{
    laboratory::{self, Scope, bytes as enc, card, end, id},
    rentals::{Cash, account},
    seats::{Seats, place},
};
use core_base::Id;
use core_checkin::Reply;
use core_gate::core_body::part_b::line::LineSeen;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::meter::Stage;
use core_gate::types::{CallAnswer, CallId, CallReq, HeldId, ReceiptEnd, Times};
use core_grant::{GrantId, Reach};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::STANDING_GRANT_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, OutcomeTold, OutsideOutcome, Pin, PortAnswer, PortCall,
    PortDecl, PortOperation, Reach as PortReach, Undo, VerbDecl,
};
use core_vault::log::log_place;
use host_node::rental::{self, Admitted, Attempt};

use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::fleet::boxes::{self, Cooldown, RefusalSeen, Refused};
use pack_gpu_jobs::fleet::window::{Authorisation, JobOptions};
use pack_gpu_jobs::forms::all_in::{self, Ask, Offer, Up};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, keys, kinds, ports, verbs, words};
use proofs_host::{Build, Vault, decode, refused};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const SECOND: u64 = 1_000;
/// What everything of one box may bill. Over the run's 600 s it is no whole number of units by the second.
const MAXIMUM: u64 = 137;
const CUTOFF: u64 = 600 * SECOND;
/// How long an order looks for a home.
const WINDOW: u64 = 3_600 * SECOND;

fn unread() -> Refusal {
    Refusal::new(
        Name::new("rental-test.unread"),
        "a stand-in reads no such input",
    )
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: enc(value),
        batch,
        ..Answer::default()
    })
}

const HOME: &str = "home-scope";
const PAIRED: &str = "box-scope";
const RESULT: &[u8] = b"a score";

fn scope(pack: &'static str) -> Scope {
    let scope = Scope::default();
    scope.known().home = Some(id(pack));
    scope.tell(id(pack), |facts| facts.devices = vec![card("gpu0", None)]);
    scope
}

const RENTER: &str = "rec-rent";
const WIRE: Name = Name::new("rec-rent.wire");
const CREATE: Name = Name::new("rec-rent.wire.create");
const TOLD: Name = Name::new("rec-rent.told");
const BOOK: Name = Name::new("rec-rent.box");

#[derive(Default)]
struct Far {
    maximum: u64,
    silent: bool,
    status: u16,
    quoted: Vec<Offer>,
    sent: Vec<Up>,
    shows: BTreeMap<Id, RentState>,
    downs: Vec<Id>,
}

#[derive(Clone)]
struct Provider(Declaration, Arc<Mutex<Far>>);

fn provider() -> Provider {
    let mut d = laboratory::operations(Name::new(RENTER), &["quote", "box", "down", "up"], &[]);
    let bytes = Name::new("rec-rent.bytes");
    let mut create = PortOperation::new(
        CREATE,
        PortReach::EffectOutside,
        bytes.clone(),
        bytes.clone(),
    );
    create.look_up = true;
    d.ports_offered = vec![PortDecl::new(WIRE, bytes.clone(), bytes.clone()).with(create)];
    d.never_sent_again = vec![(WIRE, CREATE)];
    d.effects.push(EffectDecl {
        name: CREATE,
        guarded: true,
    });
    let up = d
        .verbs
        .iter_mut()
        .find(|v| v.name == Name::new("rec-rent.up"))
        .unwrap();
    up.ports.push(PortCall::new(WIRE, CREATE));
    up.effects.push(CREATE);
    up.on_outcome = Some(TOLD);
    let told = VerbDecl::write(
        TOLD,
        bytes.clone(),
        bytes,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[Name::new("rec-rent.rows")],
    );
    d.grant_asked.powers.insert(told.power.clone());
    d.verbs.push(
        VerbDecl {
            callers: Callers::CoreOnly,
            ..told
        }
        .calling(ports::RENT, ports::RENT_UP_TOLD),
    );
    let far = Far {
        maximum: MAXIMUM,
        status: 200,
        ..Far::default()
    };
    Provider(d, Arc::new(Mutex::new(far)))
}

impl CompiledBody for Provider {
    fn pin(&self) -> Pin {
        self.0.pin()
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

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let raw = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unread())?
            .args;
        match name.as_str().rsplit_once('.').unwrap().1 {
            "quote" => {
                let ask: Ask = all_in::decode(&raw).ok_or_else(unread)?;
                let mut far = self.1.lock().unwrap();
                let ends_at = Moment(cx.at.0 + 12 * 3_600 * SECOND);
                let offer = Offer {
                    pack: Name::new(RENTER),
                    ends_at,
                    opening: 40,
                    maximum: far.maximum,
                    custody_until: Moment(ends_at.0 + CUTOFF),
                    terms: b"spot, ended by the provider".to_vec(),
                    ..laboratory::offer_for(ask, cx.at)
                };
                far.quoted.push(offer.clone());
                Ok(Answer {
                    output: all_in::encode(&offer),
                    ..Answer::default()
                })
            }
            "up" => {
                let up: Up = all_in::decode(&raw).ok_or_else(unread)?;
                if !self.1.lock().unwrap().quoted.contains(&up.offer) {
                    let word = words::RENT_TERMS_CHANGED;
                    return answer(&RentState::Refused { word }, Batch::new());
                }
                let request = core
                    .call_port(&PortCall::new(WIRE, CREATE), &raw, None)
                    .journalled()?;
                let key = RowKey::by_id(BOOK, up.key);
                let row = Draft::of(key, BOOK, cx.place, &(request.act, request.number));
                answer(&RentState::Asked, Batch::new().put(row))
            }
            "told" => {
                let told: OutcomeTold = decode(&raw);
                let request = (told.act, told.request);
                let of_this = |(key, row): (Vec<u8>, core_rows::store::Row)| {
                    (row.read::<(Id, u32)>() == Some(request)).then(|| Id::from_stored(&key))?
                };
                let rows = view.scan(&BOOK, &[]).into_iter();
                let key = rows.filter_map(of_this).next().ok_or_else(unread)?;
                let word = UpTold {
                    key,
                    sent: matches!(told.outcome, OutsideOutcome::Sent { .. }),
                    word: String::new(),
                    not_confirmed: matches!(told.outcome, OutsideOutcome::NotConfirmed),
                };
                let tell = PortCall::new(ports::RENT, ports::RENT_UP_TOLD).filled_by(gpu::PACK);
                // Delivery itself can wait for an answer. Resume the same call when it arrives.
                match core.call_port(&tell, &enc(&word), None) {
                    PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
                    other => other.answered().map(|_| Answer::default()),
                }
            }
            "box" => {
                let RentLookUp { key, .. } = decode(&raw);
                let far = self.1.lock().unwrap();
                let shown = far.shows.get(&key).cloned();
                answer(&shown.unwrap_or(RentState::CannotTell), Batch::new())
            }
            "down" => {
                let RentDown { key, .. } = decode(&raw);
                self.1.lock().unwrap().downs.push(key);
                answer(&RentState::Gone { billed_ms: None }, Batch::new())
            }
            other => panic!("unexpected operation {other}"),
        }
    }
}

impl OutsidePort for Provider {
    fn send(&self, _: Id, request: &[u8]) -> SendOutcome {
        let wire: WireRequest = decode(request);
        let up: Up = all_in::decode(&wire.payload).expect("a create is a managed frame");
        let mut far = self.1.lock().unwrap();
        far.shows.entry(up.key).or_insert(RentState::Asked);
        far.sent.push(up);
        if far.silent {
            return SendOutcome::Unknown;
        }
        let answered = FarAnswer {
            status: far.status,
            ..FarAnswer::default()
        };
        SendOutcome::Sent {
            answer: answered.encode(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

struct Rig {
    s: Seats,
    rent: GrantId,
    cash: Cash,
    far: Arc<Mutex<Far>>,
    on_the_box: Scope,
}

fn device(pin: &mut WorkloadPin) {
    pin.request = Request {
        threads: 4,
        memory_mib: 8_000,
        disk_mib: 1_000,
        devices: vec![laboratory::exclusive_gpu(16_000)],
        ..Request::default()
    };
    pin.outputs = vec!["score.txt".into()];
    pin.retry_safe = false;
}

const RENTS: &[Name] = &[verbs::BOX_QUOTE, verbs::BOX_RENT];

impl Rig {
    fn new() -> Self {
        let home = scope(HOME);
        let on_the_box = scope(PAIRED);
        let provider = provider();
        let far = provider.1.clone();
        let mut build = Build::default()
            .with_pack(
                pack_budget_presets::declaration(),
                pack_budget_presets::body(),
            )
            .with_pack(gpu::declaration(), gpu::body())
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(provider.0.clone(), provider.clone())
            .with_outside(WIRE, Arc::new(provider));
        for (name, scope) in [(HOME, &home), (PAIRED, &on_the_box)] {
            let (decl, body) =
                laboratory::named(Name::new(name), scope.clone(), crate::SCOPE_OPS, &[]);
            build = build.with_pack(decl, body);
        }
        let mut v = Vault::open(build);
        for decl in v.build.compiled.clone() {
            v.install(&decl);
        }
        v.never_ask_for_reversible_work();
        let mut cash = Cash::open(&mut v, Name::new(RENTER), 1_000);
        for key in [keys::LOOP_PLACE_EVERY, keys::LOOP_SERVE_EVERY] {
            v.put_setting(
                key,
                Trigger::Every {
                    period_ms: 500,
                    first: None,
                }
                .to_value(),
            );
        }
        v.put_setting(keys::SCOPE_FILLED_BY, Value::Text(HOME.into()));
        v.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
        cash.accounts(&mut v, &[account()]);
        cash.sign(&mut v, 1_000);
        let lead = v.let_in("Lead", None);
        let carrier = v.let_in("Carrier", None);
        let reads = [
            powers::READ,
            pack_tasks::verbs::GET,
            pack_tasks::verbs::BRIEF,
        ];
        let here = Reach::At(place());
        v.give(pack_holder(&gpu::PACK), None, &reads, here);
        let orders = [
            pack_tasks::verbs::DISPATCH,
            pack_notes::verbs::CREATE,
            verbs::WORKLOAD_PIN,
            verbs::ORDER_AUTHORIZE,
            verbs::ORDER_READ,
            verbs::ORDER_BOUND,
            verbs::ORDER_CANCEL,
        ];
        let who = Holder::person(lead.person);
        let grant = v.grant(who, None, &[&reads[..], &orders].concat(), here).0;
        // Quoting and renting can be revoked independently of the order.
        let rent = v.grant(who, None, RENTS, here);
        let powers = [&reads[..], RENTS, &[verbs::ORDER_PLACE_BOUND]].concat();
        let intake = v.give_with_line_maxima(
            Holder::person(carrier.person),
            None,
            &powers,
            here,
            BTreeMap::from([(cash.line.0, 500)]),
        );
        let room = v.make_room(place(), &[lead.person]);
        let s = Seats {
            v,
            scope: home,
            lead,
            carrier,
            room,
            grant,
            intake,
        };
        Self {
            s,
            rent,
            cash,
            far,
            on_the_box,
        }
    }

    fn ordinary(&mut self, label: &str, line: Option<Id>) -> PlaceArgs {
        let mut pin = laboratory::pin(label);
        device(&mut pin);
        let WorkloadRef { workload } = self.s.v.owner(verbs::WORKLOAD_PIN, &pin, place());
        PlaceArgs {
            rent_from: line,
            ..laboratory::order_of(workload)
        }
    }

    fn busy() -> Self {
        let mut rig = Self::new();
        let args = rig.ordinary("what the home works on", None);
        let placed: OrderOutcome = rig.s.v.owner(verbs::ORDER_PLACE, &args, place());
        rig.pass(3);
        assert_eq!(rig.placement(placed.order).unwrap().machine, id(HOME));
        assert_eq!(rig.running().len(), 1);
        rig
    }

    fn running(&self) -> Vec<Id> {
        self.s
            .scope
            .known()
            .runs
            .iter()
            .filter_map(|(&(on, key), run)| {
                (on == id(HOME) && matches!(run, ScopeState::Running { .. })).then_some(key)
            })
            .collect()
    }

    fn home_ends_its_run(&self) {
        let [key] = self.running().try_into().expect("one run at home");
        self.s.scope.ended(
            id(HOME),
            key,
            end(words::EXITED, Some(0), 5 * SECOND),
            &[("score.txt", RESULT)],
        );
    }

    fn bound(&mut self, label: &str, line: Option<Id>) -> BoundOrder {
        self.bound_with(label, line, None, 500)
    }

    fn bound_with(
        &mut self,
        label: &str,
        line: Option<Id>,
        options: Option<JobOptions>,
        budget: u64,
    ) -> BoundOrder {
        let s = &mut self.s;
        let mut job = s.job_with(s.lead, s.grant, label, false, device);
        let ticket = &mut job.ticket;
        ticket.budget = budget;
        ticket.unit = UNIT_OF_PAYER.to_string();
        ticket.deadline = Moment(s.v.now() + 24 * WINDOW);
        ticket.verdict_file = "score.txt".into();
        ticket.deliverable = ticket.verdict_file.clone();
        ticket.order.cutoff_ms = Some(CUTOFF);
        ticket.order.wait = Wait::Until(Moment(s.v.now() + WINDOW));
        ticket.order.rent_from = line;
        if let Some(options) = options {
            let request = Authorisation::Job {
                ticket: Box::new(ticket.clone()),
                options: Box::new(options),
            };
            let accepted: Id = s.call(s.lead, verbs::ORDER_AUTHORIZE, &request);
            assert_eq!(accepted, ticket.ticket);
        } else {
            s.authorize(s.lead, &job);
        }
        let order = s.redeemed(&job).0;
        s.call(s.lead, verbs::ORDER_BOUND, &OrderRef { order })
    }

    fn row<T: Serialize + DeserializeOwned>(&mut self, key: &RowKey) -> Option<T> {
        let view = self.s.v.host().gate().store_snapshot();
        view.get(key).map(|row| row.read_in_form().unwrap())
    }

    fn claim(&mut self, bound: &BoundOrder) -> Option<ClaimRow> {
        self.row(&ClaimRow::key(bound.order.order, 1))
    }

    fn state(&mut self, bound: &BoundOrder) -> ClaimState {
        self.claim(bound).expect("the attempt has a claim").state
    }

    fn placement(&mut self, order: Id) -> Option<PlacementRow> {
        let table = kinds::PLACEMENT;
        self.row(&RowKey {
            table,
            ..ClaimRow::key(order, 1)
        })
    }

    fn blocked(&mut self, bound: &BoundOrder) -> Vec<Name> {
        let order = OrderRef {
            order: bound.order.order,
        };
        let seen: OrderSeen = self.s.v.owner(verbs::ORDER_READ, &order, place());
        match seen.state.state {
            OrderState::Open { blocked, .. } => blocked.into_iter().map(|b| b.word).collect(),
            other => panic!("the order is held open: {other:?}"),
        }
    }

    fn counted(&mut self) -> (u64, u64) {
        let seen: LineSeen = self
            .s
            .v
            .owner(Name::new("line.read"), &self.cash.line, log_place());
        (seen.held, seen.spent)
    }

    fn shows(&mut self, attempt: &Attempt, resource: &str) {
        let up = RentState::Up {
            resource: resource.into(),
            rate: 1,
            machine: Some(id(PAIRED)),
        };
        let mut far = self.far.lock().unwrap();
        far.shows.insert(attempt.box_id, up);
    }

    fn far(&self) -> std::sync::MutexGuard<'_, Far> {
        self.far.lock().unwrap()
    }
    fn sent(&self) -> usize {
        self.far().sent.len()
    }

    fn pass(&mut self, times: usize) {
        for _ in 0..times {
            self.s.v.tick_after(SECOND);
        }
    }

    fn until(&mut self, at: u64) {
        while self.s.v.now() < at {
            let step = (at - self.s.v.now()).min(20 * SECOND);
            self.s.v.tick_after(step);
        }
        assert_eq!(self.s.v.now(), at);
    }

    fn waiting(label: &str) -> (Rig, BoundOrder, u64) {
        let mut rig = Rig::busy();
        let line = rig.cash.line.0;
        let bound = rig.bound(label, Some(line));
        rig.pass(1);
        let claim = rig.claim(&bound).expect("the wait for capacity is kept");
        assert_eq!(claim.state, ClaimState::Waiting);
        assert_eq!(claim.busy_since.0, rig.s.v.now());
        (rig, bound, claim.busy_since.0)
    }

    fn proposed(label: &str) -> (Rig, BoundOrder) {
        let (mut rig, bound, since) = Rig::waiting(label);
        rig.until(since + 600 * SECOND);
        assert_eq!(rig.state(&bound), ClaimState::Proposed);
        (rig, bound)
    }

    fn yes(&mut self, held: HeldId) -> Vec<Name> {
        self.s.v.answer_the_ask_of(held);
        let (_, mut refusals) = self.s.v.ticks_and_refusals(4);
        refusals.extend(self.s.v.confirm_every_open_ask().1);
        refusals.into_iter().map(|refusal| refusal.word).collect()
    }

    fn the_owner_is_asked(&mut self) {
        for person in [self.s.carrier.person, self.s.lead.person] {
            self.s.v.always_ask_for_reversible_work_of(person);
        }
    }

    fn quote(&mut self, bound: &BoundOrder) -> Result<Offer, Refusal> {
        let prove = self.s.v.signer(self.s.carrier.key);
        rental::quote(
            self.s.v.host(),
            bound,
            &self.cash.request(bound.order.order, 1),
            &prove,
        )
    }

    fn admit(&mut self, bound: &BoundOrder, offer: &Offer) -> Admitted {
        let prove = self.s.v.signer(self.s.carrier.key);
        rental::admit(self.s.v.host(), bound, 1, offer, &prove)
    }

    fn claimed(&mut self, bound: &BoundOrder, offer: &Offer) -> Attempt {
        match self.admit(bound, offer) {
            Admitted::Claimed(attempt) => attempt,
            other => panic!("the box takes the attempt: {other:?}"),
        }
    }

    fn held(&mut self, bound: &BoundOrder, offer: &Offer) -> Name {
        match self.admit(bound, offer) {
            Admitted::Held {
                why,
                provider,
                account: at,
            } => {
                assert_eq!((provider.as_str(), at), (RENTER, account()));
                why.word
            }
            other => panic!("the order stays held: {other:?}"),
        }
    }

    fn asked_at(&mut self, bound: &BoundOrder, account: Id) -> (Offer, Attempt) {
        let prove = self.s.v.signer(self.s.carrier.key);
        let args = RentArgs {
            account,
            ..self.cash.request(bound.order.order, 1)
        };
        let offer = rental::quote(self.s.v.host(), bound, &args, &prove).unwrap();
        match self.admit(bound, &offer) {
            Admitted::Asked { attempt, .. } => (offer, attempt),
            other => panic!("the rent waits for an answer: {other:?}"),
        }
    }

    fn cancel(&mut self, bound: &BoundOrder) {
        let cancel = CancelArgs {
            order: bound.order.order,
            why: words::STOPPED,
            key: None,
        };
        let stopped: OrderOutcome = self.s.v.owner(verbs::ORDER_CANCEL, &cancel, place());
        assert_eq!(stopped.state, OrderState::Cancelled);
    }

    fn proposed_again(&mut self, bound: &BoundOrder) -> u32 {
        let [off, on] = ["off", "on"].map(|word| Value::Name(Name::new(word)));
        self.s.v.put_setting(keys::MACHINE_EXECUTION, off);
        self.pass(6);
        assert_eq!(self.claim(bound), None);
        self.s.v.put_setting(keys::MACHINE_EXECUTION, on);
        self.pass(2);
        let again = self.claim(bound).expect("the home is busy again");
        self.until(again.busy_since.0 + 600 * SECOND);
        let claim = self.claim(bound).unwrap();
        assert_eq!(claim.state, ClaimState::Proposed);
        claim.round
    }

    fn direct(&mut self, args: Vec<u8>, amount: u64) -> CallAnswer {
        let input = ActInput {
            payer: Some(self.cash.line.0),
            amount: Some(amount),
            args,
            ..ActInput::default()
        }
        .encode();
        let now = self.s.v.now().to_le_bytes();
        let call = CallId::of(&[b"a direct rent", &input, &now]);
        let prove = self.s.v.signer(self.s.carrier.key);
        let lead = Holder::person(self.s.lead.person);
        let host = self.s.v.host();
        let presented = prove(&host.challenge(call));
        host.call(CallReq {
            call,
            verb: verbs::BOX_RENT,
            input,
            presented,
            for_whom: Some(lead),
            place: place(),
        })
    }

    fn home_after_a_refused_create(label: &str) -> (Rig, BoundOrder, Offer, Attempt) {
        let (mut rig, bound) = Rig::proposed(label);
        rig.far().status = 422;
        let offer = rig.quote(&bound).unwrap();
        let attempt = rig.claimed(&bound, &offer);
        rig.home_ends_its_run();
        rig.pass(6);
        assert_eq!(rig.sent(), 1, "the create left, and was refused");
        (rig, bound, offer, attempt)
    }

    fn asked_again_all_goes_back(&mut self, bound: &BoundOrder, offer: &Offer, attempt: &Attempt) {
        let machine = id(HOME);
        assert_eq!(self.state(bound), ClaimState::Home { machine });
        assert_eq!(self.counted(), (MAXIMUM, 0));
        assert_eq!(self.held(bound, offer), words::ORDER_CLAIMED);
        assert_eq!(self.counted(), (0, 0));
        assert_eq!(self.stage(attempt), Stage::Returned);
        let round = self.claim(bound).unwrap().round;
        assert_eq!(round, 2, "the home ended the round it found");
    }

    fn stage(&mut self, attempt: &Attempt) -> Stage {
        let now = Moment(self.s.v.now());
        let times = Times {
            recording: now,
            authority: now,
        };
        let gate = self.s.v.host().gate();
        let reading = gate.read_metered(attempt.lease.effect, times).unwrap();
        let reading = reading.expect("the reservation is on record");
        assert_eq!(reading.admission.lease, attempt.lease);
        reading.stage
    }
}

#[test]
fn home_or_rent() {
    home_wins();
    rent_wins(false);
    rent_wins(true);
}

fn home_wins() {
    let (mut rig, bound, since) = Rig::waiting("home first");
    let order = bound.order.order;
    let never = rig.bound("never rents", None);

    rig.until(since + 599 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Waiting);
    let early = rig.quote(&bound).unwrap_err();
    assert_eq!(early.word, words::INVALID_BINDING, "{early}");
    rig.until(since + 600 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);

    rig.s
        .v
        .put_setting(keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(900));
    rig.until(since + 899 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Waiting);
    rig.until(since + 900 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);
    let offer = rig.quote(&bound).expect("a proposal is quoted");
    assert_eq!(offer.maximum, MAXIMUM);

    rig.s
        .v
        .put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("off")));
    rig.pass(2);
    assert_eq!(rig.claim(&bound), None);
    assert!(rig.quote(&bound).is_err());
    rig.s
        .v
        .put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    rig.pass(2);
    let again = rig.claim(&bound).expect("the home is busy again");
    assert_eq!(again.state, ClaimState::Waiting);
    assert!(again.busy_since.0 > since + 900 * SECOND);
    rig.until(again.busy_since.0 + 900 * SECOND);
    let offer = rig.quote(&bound).expect("a proposal is quoted");

    rig.home_ends_its_run();
    rig.pass(4);
    let home = id(HOME);
    assert_eq!(rig.state(&bound), ClaimState::Home { machine: home });
    let placed = rig.placement(order).expect("the attempt is placed");
    assert_eq!(
        (placed.machine, placed.box_id, placed.hold),
        (home, None, None)
    );
    assert_eq!(rig.held(&bound, &offer), words::ORDER_CLAIMED);
    assert_eq!(
        rig.claim(&never),
        None,
        "an order that names no line never rents"
    );
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
}

fn rent_wins(silent: bool) {
    let (mut rig, bound) = Rig::proposed("box first");
    let order = bound.order.order;
    rig.far().silent = silent;
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);

    let ClaimState::Rented(rental) = rig.state(&bound) else {
        panic!("the box has the attempt")
    };
    assert_eq!(
        (rental.box_id, rental.attempt),
        (attempt.box_id, attempt.key)
    );
    let lease = &attempt.lease;
    let kept = (rental.lease.hold, rental.lease.effect, rental.lease.line);
    assert_eq!(kept, (lease.hold.0, lease.effect, rig.cash.line.0));
    assert_eq!(
        (rental.offer.clone(), rental.lease.amount),
        (offer.clone(), MAXIMUM)
    );
    assert!(!rental.under.is_empty() && !rental.restrictions.is_empty());
    assert!(![attempt.key, attempt.box_id].contains(&lease.effect));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 0));
    let box_key = RowKey::by_id(kinds::BOX, attempt.box_id);
    let made: BoxRow = rig.row(&box_key).expect("the box has its row");
    assert_eq!((made.state, made.ends_at), (BoxState::Asked, offer.ends_at));
    assert_eq!(made.hold, Some(lease.hold.0));

    rig.pass(2);
    let up = Up {
        key: attempt.box_id,
        offer: offer.clone(),
    };
    assert_eq!(rig.far().sent, vec![up]);
    rig.home_ends_its_run();
    let Wait::Until(window) = bound.ticket.order.wait else {
        panic!("a bound order waits up to a moment")
    };
    rig.until(window.0 + 60 * SECOND);
    rig.s.v.reopen();
    rig.pass(4);
    assert_eq!((rig.placement(order), rig.running()), (None, Vec::new()));
    assert_eq!(rig.blocked(&bound), vec![words::BOX_STANDS]);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
    assert_eq!(rig.claimed(&bound, &offer), attempt);
    let made: BoxRow = rig.row(&box_key).unwrap();
    if silent {
        assert_eq!(rig.stage(&attempt), Stage::Unknown);
        assert_eq!(made.state, BoxState::UpNotTold);
        return;
    }
    assert_eq!((made.state, made.up_told), (BoxState::Asked, Some(true)));

    rig.shows(&attempt, "box-0017");
    rig.pass(3);
    let made: BoxRow = rig.row(&box_key).unwrap();
    assert_eq!((made.state, made.ends_at), (BoxState::Up, offer.ends_at));
    assert_eq!(rig.placement(order), None);

    rig.shows(&attempt, "box-0018");
    rig.s
        .v
        .put_setting(keys::SCOPE_FILLED_BY, Value::Text(PAIRED.into()));
    rig.pass(4);
    let made: BoxRow = rig.row(&box_key).unwrap();
    let apart = (made.state, made.resource.as_deref());
    assert_eq!(apart, (BoxState::UpNotTold, Some("box-0017")));
    assert_eq!(rig.placement(order), None);
    rig.shows(&attempt, "box-0017");
    rig.pass(4);
    let placed = rig.placement(order).expect("the box runs the attempt");
    let on_the_box = (placed.machine, placed.key, placed.devices);
    let expected = (id(PAIRED), attempt.key, vec!["gpu0".to_string()]);
    assert_eq!(on_the_box, expected);
    let paid = (placed.box_id, placed.hold);
    assert_eq!(paid, (Some(attempt.box_id), Some(lease.hold.0)));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));

    rig.pass(4);
    assert!(rig.far().downs.is_empty());
    rig.on_the_box.ended(
        id(PAIRED),
        attempt.key,
        end(words::EXITED, Some(0), 5 * SECOND),
        &[("score.txt", RESULT)],
    );
    rig.pass(8);
    let output = [ClaimRow::key(order, 1).key, b"/score.txt".to_vec()].concat();
    let held: Option<OutputStored> = rig.row(&RowKey::new(kinds::OUTPUT, output));
    assert_eq!(held.expect("the output is held").hash, BlobHash::of(RESULT));
    let downs = rig.far().downs.clone();
    assert!(!downs.is_empty() && downs.iter().all(|key| *key == attempt.box_id));
    let made: BoxRow = rig.row(&box_key).unwrap();
    assert_eq!((made.state, made.ends_at), (BoxState::Gone, offer.ends_at));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

#[test]
fn live_authority_one_take() {
    let (mut rig, bound) = Rig::proposed("one take");
    let offer = rig.quote(&bound).unwrap();
    let args = rig.cash.request(bound.order.order, 1);
    let exact = [enc(&args), enc(&offer)].concat();

    for args in [exact.clone(), enc(&args)] {
        let refusal = refused(rig.direct(args, offer.maximum));
        assert_eq!(refusal.word, words::INVALID_BINDING, "{refusal}");
    }
    let frame = ActInput {
        payer: Some(rig.cash.line.0),
        amount: Some(offer.maximum),
        args: exact,
        ..ActInput::default()
    };
    let owner = rig.s.v.owner_frame(verbs::BOX_RENT, frame, place());
    assert_eq!(refused(owner).word, words::INVALID_BINDING);
    rig.pass(1);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));

    rig.s.v.take_back(rig.rent);
    let Admitted::Held { .. } = rig.admit(&bound, &offer) else {
        panic!("no live Grant, no box")
    };
    rig.pass(1);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
    let lead = Holder::person(rig.s.lead.person);
    rig.s.may(lead, RENTS);

    let attempt = rig.claimed(&bound, &offer);
    assert_eq!(rig.claimed(&bound, &offer), attempt);
    let other = Offer {
        maximum: offer.maximum - 1,
        ..offer.clone()
    };
    assert_eq!(rig.held(&bound, &other), words::BOX_STANDS);
    rig.pass(4);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
    assert_eq!(rig.stage(&attempt), Stage::Accepted);

    asked_first();
}

fn asking(label: &str) -> (Rig, BoundOrder) {
    let (mut rig, bound) = Rig::proposed(label);
    rig.the_owner_is_asked();
    (rig, bound)
}

fn asked_first() {
    let (mut rig, bound) = asking("a yes");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { held, attempt } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.pass(3);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 0));
    assert_eq!(rig.stage(&attempt), Stage::Held);
    assert_eq!(rig.yes(held), Vec::<Name>::new());
    rig.pass(3);
    assert_eq!(rig.claimed(&bound, &offer), attempt);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));

    let (mut rig, bound) = asking("a home meanwhile");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { held, .. } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.home_ends_its_run();
    rig.pass(4);
    let machine = id(HOME);
    assert_eq!(rig.state(&bound), ClaimState::Home { machine });
    rig.s.v.answer_the_ask_of(held);
    let (_, refusals) = rig.s.v.ticks_and_refusals(4);
    let refusals: Vec<Name> = refusals.into_iter().map(|refusal| refusal.word).collect();
    assert_eq!(refusals, vec![words::ORDER_CLAIMED]);
    assert_eq!(rig.held(&bound, &offer), words::ORDER_CLAIMED);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
}

#[test]
fn an_approved_rent_records_the_create_outcome() {
    let (mut rig, bound) = asking("the provider's word");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { held, attempt } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.s.v.answer_the_ask_of(held);
    let (_, refusals) = rig.s.v.ticks_and_refusals(4);
    assert!(refusals.is_empty(), "unexpected refusals: {refusals:?}");

    let asks = rig.s.v.open_asks();
    assert_eq!(asks.len(), 1, "expected only rec-rent.up: {asks:?}");
    assert_eq!(asks[0].verb, Some(Name::new("rec-rent.up")));
    let answer = rig.s.v.answer_ask_with(&asks[0], Reply::ApproveOnce);
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");

    let (receipts, refusals) = rig.s.v.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "unexpected refusals: {refusals:?}");
    assert!(
        rig.s.v.open_asks().is_empty(),
        "RENT_UP_TOLD delivery must not leave another open ask: {:?}",
        rig.s.v.open_asks()
    );
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == TOLD && r.end != ReceiptEnd::Held)
    );
    assert!(
        !receipts
            .iter()
            .any(|r| r.verb == TOLD && r.end == ReceiptEnd::Held)
    );
    let key = RowKey::by_id(kinds::BOX, attempt.box_id);
    let made: BoxRow = rig.row(&key).expect("the approved box");
    assert_eq!(made.up_told, Some(true));
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

#[test]
fn a_held_create_outcome_stays_pending() {
    let (mut rig, bound) = Rig::proposed("held delivery");
    let provider = pack_holder(&Name::new(RENTER));
    rig.s
        .v
        .always_ask_for_effect_of(gpu::effects::ROWS, provider.id);
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    let receipts = rig.s.v.ticks(4);
    let told = receipts.iter().find(|r| r.verb == TOLD).unwrap();
    assert_eq!(told.end, ReceiptEnd::Held);
    let key = RowKey::by_id(kinds::BOX, attempt.box_id);
    let made: BoxRow = rig.row(&key).expect("the claimed box");
    assert_eq!(made.up_told, None);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

#[test]
fn quote_upgrade() {
    let (mut rig, bound) = Rig::proposed("exactly this");

    let line = rig.cash.line.0;
    let ordinary = rig.ordinary("an ordinary order", Some(line));
    let placed: OrderOutcome = rig.s.v.owner(verbs::ORDER_PLACE, &ordinary, place());
    let args = rig.cash.request(placed.order, 1);
    let quote = rig.s.v.owner_answer(verbs::BOX_QUOTE, &args, place());
    assert!(matches!(quote, CallAnswer::Refused { .. }), "{quote:?}");
    let frame = ActInput {
        payer: Some(line),
        amount: Some(MAXIMUM),
        args: enc(&args),
        ..ActInput::default()
    };
    let rent = rig.s.v.owner_frame(verbs::BOX_RENT, frame, place());
    assert!(matches!(rent, CallAnswer::Refused { .. }), "{rent:?}");
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));

    type Change = fn(&mut Offer);
    let changes: [(&str, Change); 9] = [
        ("cheaper", |offer| offer.maximum -= 1),
        ("dearer", |offer| offer.maximum += 1),
        ("another price list", |offer| offer.tariff = id("another")),
        ("another unit", |offer| {
            offer.ask.currency = Name::new("line.other")
        }),
        ("a later end", |offer| offer.ends_at.0 += 1),
        ("a later expiry", |offer| offer.expires.0 += 1),
        ("another class", |offer| offer.class = "two-cards".into()),
        ("another attempt", |offer| offer.ask.job = id("another")),
        ("other terms", |offer| offer.terms.push(0)),
    ];
    for (what, change) in changes {
        let mut offer = rig.quote(&bound).unwrap();
        change(&mut offer);
        let word = rig.held(&bound, &offer);
        assert_eq!(word, words::RENT_TERMS_CHANGED, "{what}");
        assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0), "{what}");
        rig.pass(1);
    }
    let old = rig.quote(&bound).unwrap();
    rig.until(old.expires.0);
    assert_eq!(rig.held(&bound, &old), words::RENT_TERMS_CHANGED);
    rig.pass(1);

    rig.the_owner_is_asked();
    let first = rig.quote(&bound).unwrap();
    let Admitted::Asked { held: one, .. } = rig.admit(&bound, &first) else {
        panic!("the first offer waits for an answer")
    };
    assert_eq!(rig.counted(), (MAXIMUM, 0));
    rig.far().maximum = 99;
    let second = rig.quote(&bound).unwrap();
    assert_eq!(rig.held(&bound, &second), words::RENT_TERMS_CHANGED);
    assert_eq!(rig.counted(), (0, 0), "what the first one held is back");
    let round = rig.claim(&bound).unwrap().round;
    rig.pass(1);
    assert_eq!(rig.claim(&bound).unwrap().round, round + 1);
    let Admitted::Asked { held: two, attempt } = rig.admit(&bound, &second) else {
        panic!("the cheaper offer is asked about by itself")
    };
    assert_ne!(one, two);
    assert_eq!(rig.counted(), (99, 0));

    rig.s.v.answer_the_ask_of(one);
    let (_, refusals) = rig.s.v.ticks_and_refusals(4);
    let refusals: Vec<Name> = refusals.into_iter().map(|refusal| refusal.word).collect();
    assert_eq!(refusals, vec![Name::new("gate.meter_conflict")]);
    assert_eq!((rig.counted(), rig.sent()), ((99, 0), 0));
    assert_eq!(rig.yes(two), Vec::<Name>::new());
    rig.pass(3);
    assert_eq!(rig.claimed(&bound, &second), attempt);
    let up = Up {
        key: attempt.box_id,
        offer: second,
    };
    assert_eq!(rig.far().sent, vec![up]);
    assert_eq!(rig.counted(), (99, 0));
}

#[test]
fn a_failed_draw_holds_the_order_at_its_account() {
    let (mut rig, bound) = Rig::proposed("no room");
    rig.cash.sign(&mut rig.s.v, MAXIMUM - 1);
    rig.cash
        .accounts(&mut rig.s.v, &[account(), id("another account")]);
    rig.pass(1);
    let offer = rig.quote(&bound).unwrap();
    assert_eq!(rig.held(&bound, &offer), words::RENTED_CAP_REACHED);
    rig.pass(1);
    let since = rig.s.v.now();
    let capped = ClaimState::CapReached {
        provider: Name::new(RENTER),
        account: account(),
        at: Moment(since),
    };
    assert_eq!(rig.state(&bound), capped);
    assert!(rig.blocked(&bound).contains(&words::RENTED_CAP_REACHED));
    rig.cash.sign(&mut rig.s.v, 1_000);
    rig.until(since + 599 * SECOND);
    assert_eq!(rig.state(&bound), capped);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
    rig.until(since + 600 * SECOND);
    let claim = rig.claim(&bound).unwrap();
    assert_eq!((claim.state, claim.round), (ClaimState::Proposed, 2));
    let offer = rig.quote(&bound).unwrap();
    rig.claimed(&bound, &offer);
    rig.pass(2);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
}

#[test]
fn an_account_whose_box_failed_rents_no_next_box_before_the_moment_said() {
    let (mut rig, bound) = Rig::proposed("on the box");
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    rig.pass(2);
    rig.shows(&attempt, "box-0017");
    rig.s
        .v
        .put_setting(keys::SCOPE_FILLED_BY, Value::Text(PAIRED.into()));
    rig.pass(4);
    let order = bound.order.order;
    let placed = rig.placement(order).expect("the box runs the attempt");
    assert_eq!(placed.machine, id(PAIRED));

    let carrier = rig.s.carrier;
    let holder = Holder::person(carrier.person);
    rig.s.may(holder, &[boxes::REFUSAL]);
    let hold_until = Moment(rig.s.v.now() + 1_200 * SECOND);
    let told = RefusalSeen {
        order,
        n: 1,
        refused: Refused::Disk,
        hold_until,
    };
    let by_carrier = Some(carrier.key);
    let said: Cooldown = rig.s.v.done_by(by_carrier, boxes::REFUSAL, &told, place());
    assert_eq!(said.account, Some((Name::new(RENTER), account())));

    rig.s
        .v
        .put_setting(keys::SCOPE_FILLED_BY, Value::Text(HOME.into()));
    rig.pass(2);
    let next = rig.bound("the next order", Some(rig.cash.line.0));
    rig.pass(1);
    let since = rig.claim(&next).expect("it waits for the home").busy_since;
    rig.until(since.0 + 600 * SECOND);
    assert_eq!(rig.state(&next), ClaimState::Proposed);
    assert_eq!(rig.held(&next, &offer), boxes::DISK_REFUSAL);
    let refusal = rig.quote(&next).unwrap_err();
    assert_eq!(refusal.word, boxes::DISK_REFUSAL, "{refusal}");
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));

    rig.until(hold_until.0);
    let offer = rig.quote(&next).expect("the hold is over");
    rig.claimed(&next, &offer);
    rig.pass(2);
    assert_eq!((rig.counted(), rig.sent()), ((2 * MAXIMUM, 0), 2));
}

#[test]
fn a_box_is_paid_no_longer_than_the_end_its_lead_bound() {
    let mut rig = Rig::busy();
    let end = Moment(rig.s.v.now() + 6 * WINDOW);
    let options = JobOptions {
        end: Some(end),
        ..JobOptions::of_kind(Name::new("score"))
    };
    let line = rig.cash.line.0;
    let bound = rig.bound_with("a sooner end", Some(line), Some(options), 500);
    assert!(end < bound.ticket.deadline);
    rig.pass(1);
    let since = rig.claim(&bound).expect("it waits for the home").busy_since;
    rig.until(since.0 + 600 * SECOND);
    let claim = rig.claim(&bound).unwrap();
    let stands = (claim.state, claim.facts.deadline);
    assert_eq!(stands, (ClaimState::Proposed, end));

    let refusal = rig.quote(&bound).unwrap_err();
    assert_eq!(refusal.word, words::RENT_TERMS_CHANGED, "{refusal}");
    let offer = rig.far().quoted.last().unwrap().clone();
    assert_eq!(offer.ask.limit, end);
    assert!(end < offer.custody_until && offer.custody_until < bound.ticket.deadline);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
}

#[test]
fn the_create_of_an_order_stopped_before_it_left_does_not_leave() {
    let (mut rig, bound) = Rig::proposed("stopped");
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    let cancel = CancelArgs {
        order: bound.order.order,
        why: words::STOPPED,
        key: None,
    };
    let by_lead = Some(rig.s.lead.key);
    let stopped: OrderOutcome = rig
        .s
        .v
        .done_by(by_lead, verbs::ORDER_CANCEL, &cancel, place());
    assert_eq!(stopped.state, OrderState::Cancelled);
    rig.s.v.ticks_and_refusals(4);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 0));
    assert_eq!(rig.held(&bound, &offer), words::RENT_TERMS_CHANGED);
    assert_eq!((rig.counted(), rig.sent()), ((0, 0), 0));
    assert_eq!(rig.stage(&attempt), Stage::Returned);

    let (mut rig, bound) = Rig::proposed("a lower limit");
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    rig.cash.sign(&mut rig.s.v, MAXIMUM - 1);
    rig.s.v.ticks_and_refusals(4);
    rig.pass(4);
    assert_eq!(rig.sent(), 0);
    let claim = rig.claim(&bound).expect("the attempt is open again");
    assert_eq!((claim.state, claim.round), (ClaimState::Waiting, 2));
    assert!(rig.quote(&bound).is_err());
    assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
    assert_eq!(
        (rig.counted(), rig.stage(&attempt)),
        ((0, 0), Stage::Returned)
    );
}

#[test]
fn a_box_that_was_never_made_is_not_claimed_once_a_home_has_the_attempt() {
    let (mut rig, bound, offer, attempt) = Rig::home_after_a_refused_create("a refused create");
    rig.asked_again_all_goes_back(&bound, &offer, &attempt);
}

#[test]
fn a_limit_signed_after_a_refused_create_strands_no_reservation() {
    let (mut rig, bound, offer, attempt) = Rig::home_after_a_refused_create("then a new limit");
    rig.cash.sign(&mut rig.s.v, 900);
    rig.asked_again_all_goes_back(&bound, &offer, &attempt);
}

#[test]
fn a_limit_signed_after_a_home_overtook_a_question_strands_no_reservation() {
    let (mut rig, bound) = asking("a home, then a new limit");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { attempt, .. } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.home_ends_its_run();
    rig.pass(4);
    rig.cash.sign(&mut rig.s.v, 900);
    rig.asked_again_all_goes_back(&bound, &offer, &attempt);
}

#[test]
fn a_proposal_that_was_taken_back_keeps_nothing_reserved() {
    let (mut rig, bound) = asking("a longer wait");
    let offer = rig.quote(&bound).unwrap();
    let Admitted::Asked { attempt, .. } = rig.admit(&bound, &offer) else {
        panic!("the rent waits for an answer")
    };
    rig.s
        .v
        .put_setting(keys::RENT_OVERFLOW_AFTER_SECS, Value::Int(900));
    rig.pass(1);
    let claim = rig.claim(&bound).unwrap();
    assert_eq!((claim.state, claim.round), (ClaimState::Waiting, 1));
    rig.cash.sign(&mut rig.s.v, 900);
    assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
    assert_eq!(
        (rig.counted(), rig.stage(&attempt)),
        ((0, 0), Stage::Returned)
    );
}

#[test]
fn forgotten_proposed_claim_returns_reservation_on_cancel_and_machine_off() {
    for cancelled in [true, false] {
        let (mut rig, bound) = asking("a question nobody waits for");
        let (offer, attempt) = rig.asked_at(&bound, account());
        assert_eq!(rig.claim(&bound).unwrap().round, 1);
        if cancelled {
            rig.cancel(&bound);
        } else {
            rig.s
                .v
                .put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("off")));
        }
        rig.pass(2);
        assert_eq!(rig.claim(&bound), None, "cancelled: {cancelled}");
        assert_eq!(
            (rig.counted(), rig.stage(&attempt)),
            ((MAXIMUM, 0), Stage::Held)
        );

        assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
        assert_eq!(
            (rig.counted(), rig.stage(&attempt)),
            ((0, 0), Stage::Returned),
            "cancelled: {cancelled}"
        );
    }
}

#[test]
fn forgotten_claim_preserves_monotonic_round_and_prevents_replay_or_stranding() {
    let (mut rig, bound) = Rig::proposed("a box that was never made");
    rig.far().status = 422;
    let offer = rig.quote(&bound).unwrap();
    let never_made = rig.claimed(&bound, &offer);
    assert_eq!(rig.proposed_again(&bound), 2);
    assert_eq!((rig.counted(), rig.sent()), ((MAXIMUM, 0), 1));
    assert_eq!(rig.held(&bound, &offer), words::RENT_TERMS_CHANGED);
    assert_eq!(
        (rig.counted(), rig.stage(&never_made)),
        ((0, 0), Stage::Returned)
    );

    rig.the_owner_is_asked();
    rig.pass(1);
    let (_, third) = rig.asked_at(&bound, account());
    assert_eq!(rig.claim(&bound).unwrap().round, 3);
    assert_eq!(rig.proposed_again(&bound), 4);
    let (offer, fourth) = rig.asked_at(&bound, account());
    assert_eq!(
        (rig.stage(&third), rig.stage(&fourth)),
        (Stage::Returned, Stage::Held)
    );
    assert_eq!(rig.counted(), (MAXIMUM, 0));

    rig.cancel(&bound);
    assert_eq!(rig.held(&bound, &offer), words::INVALID_BINDING);
    assert_eq!(
        (rig.counted(), rig.stage(&fourth)),
        ((0, 0), Stage::Returned)
    );
    rig.pass(2);
    assert_eq!(rig.sent(), 1, "only the refused create ever left");
}

#[test]
fn a_box_rented_at_one_account_leaves_nothing_reserved_at_another() {
    let (mut rig, bound) = Rig::proposed("two accounts");
    let other = id("another account");
    rig.cash.accounts(&mut rig.s.v, &[account(), other]);
    let asks = [rig.s.carrier.person, rig.s.lead.person]
        .map(|person| rig.s.v.always_ask_for_reversible_work_of(person));
    let (elsewhere, question) = rig.asked_at(&bound, other);
    for row in asks {
        rig.s.v.take_back_mode_row(row);
    }
    let offer = rig.quote(&bound).unwrap();
    let attempt = rig.claimed(&bound, &offer);
    assert_eq!(rig.counted(), (2 * MAXIMUM, 0));

    let Admitted::Held { why, .. } = rig.admit(&bound, &elsewhere) else {
        panic!("the box has the attempt")
    };
    assert_eq!(why.word, words::BOX_STANDS);
    assert_eq!(
        (rig.counted(), rig.stage(&question)),
        ((MAXIMUM, 0), Stage::Returned)
    );
    assert_eq!(rig.claimed(&bound, &offer), attempt);
}

#[test]
fn a_round_is_not_counted_against_what_the_one_before_it_gave_back() {
    let (mut rig, bound) = Rig::proposed("room for one box");
    rig.cash.sign(&mut rig.s.v, 2 * MAXIMUM - 1);
    rig.far().status = 422;
    let offer = rig.quote(&bound).unwrap();
    rig.claimed(&bound, &offer);
    rig.pass(6);
    let claim = rig.claim(&bound).unwrap();
    assert_eq!((claim.state, claim.round), (ClaimState::Waiting, 2));
    assert_eq!(rig.counted(), (MAXIMUM, 0));

    rig.far().status = 200;
    rig.until(claim.busy_since.0 + 600 * SECOND);
    let offer = rig.quote(&bound).unwrap();
    rig.claimed(&bound, &offer);
    assert_eq!(rig.counted(), (MAXIMUM, 0));
}

// Guards against a carrier renting past the budget the lead set for this order.
#[test]
fn a_rent_whose_maximum_is_above_the_tickets_budget_is_refused() {
    let mut rig = Rig::busy();
    let line = rig.cash.line.0;
    let bound = rig.bound_with("over the ticket budget", Some(line), None, MAXIMUM - 1);
    rig.pass(1);
    let since = rig
        .claim(&bound)
        .expect("the wait for capacity is kept")
        .busy_since
        .0;
    rig.until(since + 600 * SECOND);
    assert_eq!(rig.state(&bound), ClaimState::Proposed);
    let offer = rig.quote(&bound).unwrap();
    assert_eq!(offer.maximum, MAXIMUM);
    assert!(
        offer.maximum > bound.ticket.budget,
        "the offer is above the ticket's budget: {offer:?}"
    );
    let args = rig.cash.request(bound.order.order, 1);
    let exact = [enc(&args), enc(&offer)].concat();
    let refusal = refused(rig.direct(exact, offer.maximum));
    assert_eq!(refusal.word, words::QUOTE_SHORT, "{refusal:?}");
    assert_eq!(
        (rig.counted(), rig.sent()),
        ((0, 0), 0),
        "nothing was charged and no create left"
    );
}
