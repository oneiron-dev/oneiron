//! The model, room and meter ports must answer other packs under the same rules as GPU.

use super::catalogue::{Catalogue, UNIT_FORM, texts, unit};
use crate::laboratory::{self, Scope, bytes, frame, id};
use crate::meter::{Booking, lead_line, metered, on_raw_gate, placed, quote, reserve};
use crate::seats::{Job, Seats, build as seats_build, denied, elsewhere, now, place};
use core_gate::core_body::part_a::{pack as pack_body, setting};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::Quote;
use core_gate::types::{CallId, ReadState};
use core_grant::{GrantId, Reach};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::{Value, place_key};
use core_pack_api::gate_facts::{
    self, CallOutcomeAnswer, CallOutcomeRequest, EffectMoneyRequest, HoldsPowerAnswer,
    HoldsPowerRequest, MeterBookingAnswer, MeterBookingRequest, MeterSettlementRequest,
    MeterShortageAnswer, MeterShortageRequest, OpeningIntakeRequest, PersonSettingRequest,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, PortCall, RequestFrame, Undo, VerbDecl, Version, read_input,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, jobs, keys, kinds, ports, verbs, words};
use pack_model_routing as routing;
use pack_model_routing::forms::{self as model, CatalogueForLeadAnswer, CatalogueForLeadAsk};
use pack_talk as talk;
use pack_talk::forms::{self as talk_forms, CarryStanding, RoomStandingAnswer, RoomStandingAsk};
use proofs_host::{Build, Vault, decode, done, openings::at};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const PORCH: Name = Name::new("porch");
const PORCH_PROBE: Name = Name::new("porch.probe");
const PORCH_UNDECLARED: Name = Name::new("porch.undeclared");
const PORCH_INTERNAL: Name = Name::new("porch.call_internal");
const PORCH_GUARDS: Name = Name::new("porch.guards");
const PORCH_WRITE: Name = Name::new("porch.write");
const RIVAL: Name = Name::new("rival");
const RIVAL_GUARDS: Name = Name::new("rival.guards");
const RIVAL_WRITE: Name = Name::new("rival.write");
const LAUNCH: Name = Name::new("linux-scope.host.launch");
const SECONDS: u64 = 80;

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Question {
    Catalogue(CatalogueForLeadAsk),
    Standing(RoomStandingAsk),
    Fact(Name, Vec<u8>),
}

impl Question {
    fn call(self, core: &dyn CoreCalls) -> Result<Vec<u8>, Refusal> {
        let (port, request) = match self {
            Self::Catalogue(args) => (
                PortCall::new(routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD)
                    .filled_by(routing::PACK),
                bytes(&args),
            ),
            Self::Standing(args) => (
                PortCall::new(talk::ports::ROOM, talk::ports::ROOM_STANDING).filled_by(talk::PACK),
                bytes(&args),
            ),
            Self::Fact(operation, args) => (PortCall::new(gate_facts::PORT, operation), args),
        };
        core.call_port(&port, &request, None).answered()
    }
}

// Both packs can read meter shortages and write their own ticket. Only Rival declares a launch.
struct Caller(Declaration);

fn link_caller(v: &mut Vault, pack: Name) -> Declaration {
    let name = |suffix: &str| Name::parse(&format!("{pack}.{suffix}")).unwrap();
    let (input, output) = (name("form.in"), name("form.out"));
    let read = |verb| VerbDecl::read(verb, input.clone(), output.clone());
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(name("row"), name("row"), Shape::Table)];
    d.effects = vec![EffectDecl {
        name: name("rows"),
        guarded: false,
    }];
    let mut guards = read(name("guards")).calling(gate_facts::PORT, gate_facts::METER_SHORTAGE);
    let mut write = VerbDecl::write(
        name("write"),
        input.clone(),
        output.clone(),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[name("rows")],
    );
    if pack == RIVAL {
        write = write.calling(ports::SCOPE, ports::SCOPE_LAUNCH);
    } else {
        let model = |verb: VerbDecl| {
            verb.calling(routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD)
        };
        let probe = model(read(PORCH_PROBE))
            .calling(talk::ports::ROOM, talk::ports::ROOM_STANDING)
            .calling(gate_facts::PORT, gate_facts::METER_BOOKING);
        d.verbs = vec![probe, read(PORCH_UNDECLARED), read(PORCH_INTERNAL)];
        guards = model(guards);
        for op in [
            gate_facts::PERSON_SETTING,
            gate_facts::HOLDS_POWER,
            gate_facts::METER_SETTLEMENT,
            gate_facts::OPENING_INTAKE,
            gate_facts::EFFECT_MONEY,
            gate_facts::CALL_OUTCOME,
        ] {
            guards = guards.calling(gate_facts::PORT, op);
        }
    }
    d.verbs.extend([guards, write]);
    let build = std::mem::take(&mut v.build);
    v.build = build.with_pack(d.clone(), Caller(d.clone()));
    v.reopen();
    d
}

impl CompiledBody for Caller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .expect("declared caller");
        let args = read_input(verb, &cx.place, input)?.args;
        let mut answer = Answer::default();
        answer.output = if *name == PORCH_INTERNAL {
            let old = Name::new("gate.internal.detached_facts");
            match core.call_verb(&old, &frame(args).encode()) {
                core_pack_api::InnerCall::Done(out) => out,
                core_pack_api::InnerCall::Refused(r) => return Err(r),
                _ => panic!("the removed verb must refuse explicitly"),
            }
        } else if *name == PORCH_WRITE || *name == RIVAL_WRITE {
            let key: Id = decode(&args);
            let kind = self.0.kinds[0].name.clone();
            let row = RowKey::by_id(kind.clone(), key);
            answer.batch = Batch::new().put(Draft::of(row.clone(), kind, cx.place, &key));
            bytes(&row)
        } else if *name == PORCH_PROBE {
            let [model, talk, booking]: [Question; 3] = decode(&args);
            bytes(&[model.call(core)?, talk.call(core)?, booking.call(core)?])
        } else {
            bytes(&decode::<Question>(&args).call(core)?)
        };
        Ok(answer)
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

const PLAN_ROLE: &str = "detached";
const PLAN_ROLE_KEY: &str = "detached.easy";
const CEILING_MS: u64 = 120_000;

fn set_carry(v: &mut Vault, room: Id, lead: Id) -> Id {
    let job = Value::Map(
        [
            ("via".into(), Value::Text("ticket".into())),
            ("accepts".into(), texts(&["job"])),
        ]
        .into(),
    );
    let handlers = Value::Map([("job".into(), job)].into());
    let entry = Value::Map(
        [
            ("room".into(), Value::Text(room.to_hex())),
            ("lead".into(), Value::Text(lead.to_hex())),
            ("handlers".into(), handlers),
        ]
        .into(),
    );
    let carry = Value::Map([(place_key(&place()), entry)].into());
    let ans = v.set_signed(None, talk::keys::CARRY, carry);
    let (_, receipt) = done(ans, &setting::SET);
    receipt.acts[0].id()
}

fn make_plan_v1_job(s: &mut Seats, tag: &str, catalogue: &Catalogue) -> Job {
    let selection = catalogue.select(s, PLAN_ROLE, PLAN_ROLE_KEY.into(), 0, CEILING_MS);
    let input_hash = file_hash(tag.as_bytes());
    let entry = "bin/run";
    let input = "data.bin";
    let machine = s.v.this_machine().id;
    let hash = file_hash(entry.as_bytes());
    let mut job = s.job_with(s.lead, s.grant, tag, false, |pin| {
        *pin = unit(entry, hash, (input, input_hash), 5_000);
    });
    selection.put_in(&mut job.ticket);
    job.ticket.deliverable = "RESULT".into();
    job.ticket.verdict_file = "VERDICT".into();
    job.ticket.budget = CEILING_MS.div_ceil(1_000);
    job.ticket.entry = entry.into();
    job.ticket.inputs = vec![(input.into(), input_hash)];
    job.ticket.order.cutoff_ms = Some(CEILING_MS);
    job.ticket.order.limits.machines = vec![machine];
    job.ticket.order.wishes.machine = Some(machine);
    job
}

fn scope_launch_body(key: Id) -> Vec<u8> {
    bytes(&ScopeLaunch {
        key,
        scope_form: laboratory::STAND_IN,
        spec: Vec::new(),
        args: Vec::new(),
        request: Request::default(),
        devices: Vec::new(),
        cutoff_at: None,
        require: Vec::new(),
        network: NETWORK_NONE,
        outputs: Vec::new(),
    })
}

struct MeteredLaunchPort {
    lines: BTreeMap<Place, LineId>,
    quote_calls: Arc<AtomicUsize>,
}

impl OutsidePort for MeteredLaunchPort {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Failed {
            why: "probe only".into(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        operation == Some(&LAUNCH)
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        place: Place,
        operation: Option<&Name>,
        request: &[u8],
        _now: Moment,
    ) -> Result<Quote, Refusal> {
        self.quote_calls.fetch_add(1, Ordering::SeqCst);
        let unavailable = |why| Refusal::new(Name::new("gate.meter_unavailable"), why);
        if !self.meters_operation(operation) {
            return Err(unavailable("unexpected operation"));
        }
        let frame = RequestFrame::read(request).ok_or_else(|| unavailable("frame unreadable"))?;
        let ask: ScopeLaunch =
            postcard::from_bytes(&frame.body).map_err(|_| unavailable("launch unreadable"))?;
        let line_id = self
            .lines
            .get(&place)
            .ok_or_else(|| unavailable("line missing"))?;
        let line_row = core_line::read_line(&read.snapshot, line_id)
            .ok_or_else(|| unavailable("line missing"))?;
        Ok(quote(
            IssuerRequest {
                issuer: line_row.issuer,
                generation: line_row.generation,
                hold: HoldRequest {
                    line: *line_id,
                    amount: SECONDS,
                    unit: line_row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            ask.key,
            person,
        ))
    }
}

fn old_seats() -> (Seats, Declaration) {
    let mut old_gpu = gpu::declaration();
    old_gpu.version = Version::new(0, 0, 9);
    for v in &mut old_gpu.verbs {
        v.ports.retain(|p| {
            p.port != gate_facts::PORT
                && p.port != ports::MODEL_CATALOGUE
                && p.port != ports::TALK_ROOM
        });
    }
    old_gpu
        .keys
        .retain(|k| k.name != keys::MODELS_FILLED_BY && k.name != keys::ROOM_FILLED_BY);

    let mut old_model = routing::declaration();
    let mut old_talk = talk::declaration();
    for (pack, port, verb) in [
        (
            &mut old_model,
            routing::port::CATALOGUE,
            routing::verbs::CATALOGUE_FOR_LEAD,
        ),
        (&mut old_talk, talk::ports::ROOM, talk::verbs::ROOM_STANDING),
    ] {
        pack.version = Version::new(0, 0, 9);
        pack.ports_offered.retain(|p| p.name != port);
        pack.ports_filled.retain(|p| *p != port);
        pack.verbs.retain(|v| v.name != verb);
        pack.forms.clear();
    }
    let seats = Seats::before(old_gpu, old_talk);
    (seats, old_model)
}

fn launch_meter(
    s: &mut Seats,
    lines: impl IntoIterator<Item = (Place, LineId)>,
) -> Arc<AtomicUsize> {
    let quote_calls = Arc::new(AtomicUsize::new(0));
    let meter = MeteredLaunchPort {
        lines: lines.into_iter().collect(),
        quote_calls: quote_calls.clone(),
    };
    let build = std::mem::take(&mut s.v.build);
    s.v.build = build.with_outside(Name::new("linux-scope.host"), Arc::new(meter));
    s.v.reopen();
    quote_calls
}

fn write_ticket(s: &mut Seats, verb: Name, at: Place, tag: &str) -> RowKey {
    s.v.done_by(Some(s.lead.key), verb, &id(tag), at)
}

fn shortage(
    s: &mut Seats,
    verb: Name,
    at: Place,
    ticket_key: &RowKey,
    effect: Id,
    body: Vec<u8>,
) -> bool {
    let ask = MeterShortageRequest {
        effect,
        ticket_key: ticket_key.clone(),
        operation: LAUNCH,
        frame: RequestFrame {
            host: "linux-scope.host".into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            body,
            ..Default::default()
        },
    };
    let fact = Question::Fact(gate_facts::METER_SHORTAGE, ask.encode());
    let raw: Vec<u8> = s.v.done_by(Some(s.lead.key), verb, &fact, at);
    MeterShortageAnswer::read(&raw).unwrap().short
}

fn no_room(s: &mut Seats, line: LineId, verb: Name, effect: Id) {
    let refusal = reserve(s, line, verb, effect, SECONDS, Booking::Probe).unwrap_err();
    assert_eq!(refusal.word.as_str(), "gate.meter_no_room");
}

fn assert_full(s: &mut Seats, order: Id) {
    let status: OrderStatusSeen = s.call(s.lead, verbs::ORDER_STATUS, &OrderRef { order });
    assert_eq!(status.reason, Some(words::CAP_FULL));
    assert_eq!(status.blocker.unwrap().word, words::CAP_FULL);
}

// Probe both the valid ticket key and a malformed key with a slash separator.
fn place_unstarted(s: &mut Seats, tag: &str) -> (Id, Id, [RowKey; 2]) {
    let (job, order) = s.ordered(tag);
    let _: PassReport = s.v.owner(jobs::LOOP_PLACE, &(), place());
    let ticket = job.ticket.ticket;
    let real = RowKey::new(kinds::TICKET, bytes(&(place(), ticket)));
    let mut bad = core_pack_api::rows::form::encode(&place()).unwrap();
    bad.push(b'/');
    bad.extend(ticket.to_stored());
    let effect = s.seen(order).placements[0].1.key;
    (order, effect, [real, RowKey::new(kinds::TICKET, bad)])
}

#[test]
fn must_prove_1_porch_gets_same_answers_as_gpu_undeclared_stops_and_gate_internal_is_no_such_verb()
{
    let mut s = Seats::open();
    let build = std::mem::take(&mut s.v.build);
    s.v.build = build.with_pack(routing::declaration(), routing::body());
    let porch = link_caller(&mut s.v, PORCH);
    s.v.install(&routing::declaration());
    s.v.install(&porch);

    let porch_grant = s.v.grant(
        Holder::person(s.lead.person),
        None,
        &[
            verbs::ORDER_STATUS,
            PORCH_PROBE,
            PORCH_UNDECLARED,
            PORCH_INTERNAL,
            PORCH_GUARDS,
            PORCH_WRITE,
            routing::verbs::OFFERS,
        ],
        Reach::At(place()),
    );
    s.may(pack_holder(&gpu::PACK), &[routing::verbs::OFFERS]);
    let machine = s.v.this_machine();
    s.may(machine, &[PORCH_GUARDS]);
    s.scope
        .tell(machine.id, |facts| facts.scopes.push(UNIT_FORM));

    let catalogue = Catalogue::stock(&mut s.v, [PLAN_ROLE_KEY.into()]);
    s.v.give(
        Holder::person(s.lead.person),
        None,
        &[
            setting::SET,
            proofs_host::setting_key_power(&routing::keys::AGENT_MODELS).expect("key power"),
            routing::verbs::OFFERS,
        ],
        Reach::Vault,
    );
    let agent_models_set = s.v.set_signed_at(
        Some(s.lead.key),
        routing::keys::AGENT_MODELS,
        core_pack_api::decls::setting::SettingPlace::Person(s.lead.person.0),
        texts(&["house/primary"]),
    );
    done(agent_models_set, &setting::SET);

    let carry_act = set_carry(&mut s.v, s.room, s.lead.person.0);

    let line = lead_line(&mut s, place(), 100);
    let (_, order, placement_key) = placed(&mut s, "porch same order");
    let admission = metered(&mut s, line, placement_key, 42);
    s.pass();

    let gpu_status: OrderStatusSeen = s.call(s.lead, verbs::ORDER_STATUS, &OrderRef { order });
    assert_eq!(gpu_status.reservation, Some(admission.lease.hold.0));
    assert_eq!(gpu_status.maximum, Some(42));

    let lead = s.lead.person.0;
    let grant = porch_grant.0;
    let effect = placement_key;
    let model = |power| Question::Catalogue(CatalogueForLeadAsk { lead, grant, power });
    let talk = Question::Standing(RoomStandingAsk {
        room: s.room,
        person: lead,
    });
    let booking = Question::Fact(
        gate_facts::METER_BOOKING,
        MeterBookingRequest { effect }.encode(),
    );
    let probe = [model(PORCH_PROBE), talk.clone(), booking.clone()];
    let [offers, room, record]: [Vec<u8>; 3] = s.call(s.lead, PORCH_PROBE, &probe);
    let facts = decode::<CatalogueForLeadAnswer>(&offers).facts.unwrap();
    assert_eq!(facts.rule_revision, Some(catalogue.rules));
    assert_eq!(facts.agent_models, vec!["house/primary".to_string()]);
    let seen_offers: BTreeMap<String, Id> = facts
        .offers
        .iter()
        .map(|row| {
            let decoded: model::OfferRow = core_pack_api::rows::form::decode(&row.body).unwrap();
            (decoded.name, row.version)
        })
        .collect();
    assert_eq!(seen_offers, catalogue.offers);
    assert_eq!(facts.providers.len(), 1);
    assert_eq!(facts.models.len(), 2);
    let from_porch = Catalogue {
        rules: facts.rule_revision.unwrap(),
        offers: seen_offers,
    };
    let gpu_plan_job = make_plan_v1_job(&mut s, "porch-gpu-same-catalogue", &from_porch);
    for (rule, why) in [
        (
            "plan-v1:0A".to_owned(),
            "no valid detached job plan binding here for this caller",
        ),
        (
            format!("{}00", gpu_plan_job.ticket.rule),
            "no valid job binding here for this caller",
        ),
    ] {
        let wrong = JobTicket {
            rule,
            ..gpu_plan_job.ticket.clone()
        };
        let refusal =
            proofs_host::refused(s.v.call_as(&s.lead.key, verbs::ORDER_AUTHORIZE, &wrong, place()));
        assert_eq!(refusal, Refusal::new(words::INVALID_BINDING, why));
    }
    s.authorize(s.lead, &gpu_plan_job);

    let room: RoomStandingAnswer = decode(&room);
    assert!(room.in_room);
    assert_eq!(
        room.carry,
        CarryStanding::Good {
            act: carry_act,
            room: s.room,
            lead: s.lead.person.0,
        }
    );

    let held = MeterBookingAnswer::read(&record).unwrap().held.unwrap();
    assert_eq!(Some(held.hold), gpu_status.reservation);
    assert_eq!(Some(held.booked_seconds), gpu_status.maximum);

    for query in [model(PORCH_UNDECLARED), talk, booking] {
        let word = s.no(s.lead, PORCH_UNDECLARED, &query);
        assert_eq!(word, core_gate::effect::words::OPERATION_NOT_DECLARED);
    }
    let hidden = core_gate::words::NO_SUCH_VERB;
    assert_eq!(
        s.no(s.lead, PORCH_INTERNAL, &(lead, grant, place())),
        hidden
    );
    let holder = Holder::person(s.lead.person);
    let intake = OpeningIntakeRequest {
        conversation: id("conv"),
        turn: id("turn"),
        author: lead,
        room_id: s.room,
        verb: PORCH_PROBE,
        receipt: id("rcpt"),
        published_at: Moment(0),
    };
    let setting = PersonSettingRequest {
        key: routing::keys::ROLES,
        person: lead,
        grant,
        power: PORCH_GUARDS,
    };
    let money = EffectMoneyRequest {
        effect,
        place: Some(elsewhere()),
    };
    let settlement = MeterSettlementRequest { effect };
    use Question::Fact;
    let power = |power| {
        Fact(
            gate_facts::HOLDS_POWER,
            HoldsPowerRequest { holder, power }.encode(),
        )
    };
    let intake = Fact(gate_facts::OPENING_INTAKE, intake.encode());
    for ask in [
        model(verbs::ORDER_AUTHORIZE),
        Fact(gate_facts::PERSON_SETTING, setting.encode()),
        power(verbs::MACHINE_LIST),
        Fact(gate_facts::METER_SETTLEMENT, settlement.encode()),
        intake.clone(),
        Fact(gate_facts::EFFECT_MONEY, money.encode()),
    ] {
        assert_eq!(s.no(s.lead, PORCH_GUARDS, &ask), hidden, "{ask:?}");
    }
    assert_eq!(denied(s.machine(PORCH_GUARDS, &intake)), hidden);
    let own: Vec<u8> = s.call(s.lead, PORCH_GUARDS, &power(PORCH_PROBE));
    assert!(HoldsPowerAnswer::read(&own).unwrap().holds);
    let query = CallOutcomeRequest {
        call_name: "no-such-named-call".into(),
        verb: PORCH_PROBE,
        input_frame: vec![],
        changed_table: kinds::ORDER,
        changed_prefix: vec![],
    };
    let query = Fact(gate_facts::CALL_OUTCOME, query.encode());
    let raw: Vec<u8> = s.call(s.lead, PORCH_GUARDS, &query);
    assert_eq!(
        CallOutcomeAnswer::read(&raw).unwrap(),
        CallOutcomeAnswer::NotFound
    );

    // The lead sees both kinds of shortage. Porch has no launch authority in either place.
    let (order, persisted, tickets) = place_unstarted(&mut s, "shortage-budget-fact");
    no_room(&mut s, line, verbs::ORDER_AUTHORIZE, persisted);
    assert_full(&mut s, order);
    s.v.give(
        holder,
        None,
        &[PORCH_GUARDS, PORCH_WRITE],
        Reach::At(elsewhere()),
    );
    let own = write_ticket(&mut s, PORCH_WRITE, place(), "porch-own-row-here");
    let other = write_ticket(&mut s, PORCH_WRITE, elsewhere(), "porch-own-row-elsewhere");
    let dummy = RowKey::by_id(kinds::TICKET, id("dummy-ticket"));
    let concealed = |s: &mut Seats, tickets: &[RowKey; 2], effect, body: Vec<u8>| {
        for (at, key) in [(place(), &own), (elsewhere(), &other)] {
            for ticket in tickets.iter().chain([&dummy, key]) {
                for body in [body.clone(), vec![]] {
                    let short = shortage(s, PORCH_GUARDS, at, ticket, effect, body);
                    assert!(!short, "{at:?} {ticket:?} {effect:?}");
                }
            }
        }
    };
    concealed(&mut s, &tickets, persisted, vec![1, 2, 3]);
    let calls = launch_meter(&mut s, [(place(), line)]);
    let (order, live, tickets) = place_unstarted(&mut s, "shortage-live-cap");
    assert_full(&mut s, order);
    assert!(calls.swap(0, Ordering::SeqCst) > 0);
    concealed(&mut s, &tickets, live, scope_launch_body(live));

    assert!(!shortage(
        &mut s,
        PORCH_GUARDS,
        place(),
        &own,
        persisted,
        scope_launch_body(persisted)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn meter_shortage_fails_closed_when_no_pack_declares_outside_launch() {
    let mut s = Seats::open_without_launch_host();
    let linked = link_caller(&mut s.v, PORCH);
    s.v.install(&linked);
    s.v.give(
        Holder::person(s.lead.person),
        None,
        &[verbs::ORDER_STATUS, PORCH_GUARDS, PORCH_WRITE],
        Reach::At(place()),
    );
    set_carry(&mut s.v, s.room, s.lead.person.0);
    let machine = s.v.this_machine();
    s.scope
        .tell(machine.id, |facts| facts.scopes.push(UNIT_FORM));

    let line = lead_line(&mut s, place(), 50);
    let quote_calls = launch_meter(&mut s, [(place(), line)]);
    let (_, order_live, placement_live) = placed(&mut s, "undeclared-live-cap");
    quote_calls.store(0, Ordering::SeqCst);

    let own = write_ticket(&mut s, PORCH_WRITE, place(), "porch-undeclared-here");

    assert!(!shortage(
        &mut s,
        PORCH_GUARDS,
        place(),
        &own,
        placement_live,
        scope_launch_body(placement_live)
    ));
    assert_eq!(quote_calls.load(Ordering::SeqCst), 0);
    let gpu_status: OrderStatusSeen =
        s.call(s.lead, verbs::ORDER_STATUS, &OrderRef { order: order_live });
    assert_ne!(gpu_status.reason, Some(words::CAP_FULL));
    assert_eq!(quote_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn meter_shortage_has_no_cross_pack_or_cross_place_oracle_and_enforces_quote_effect() {
    // Rival reaches the same outside launch through gpu.scope as GPU does.
    let mut s = Seats::open();
    let linked = link_caller(&mut s.v, RIVAL);
    s.v.install(&linked);
    for at_place in [place(), elsewhere()] {
        s.v.give(
            Holder::person(s.lead.person),
            None,
            &[RIVAL_GUARDS, RIVAL_WRITE],
            Reach::At(at_place),
        );
    }

    let line_here = lead_line(&mut s, place(), 100);
    let line_elsewhere = lead_line(&mut s, elsewhere(), 50);
    launch_meter(
        &mut s,
        [(place(), line_here), (elsewhere(), line_elsewhere)],
    );
    let gpu_booked = id("oracle-gpu-booked");
    let gpu_full = id("oracle-gpu-no-room");
    let booked = id("oracle-rival-booked-here");
    let full = id("oracle-rival-no-room-here");
    let fresh = id("oracle-fresh-unrecorded");
    for (verb, effect, amount, denied) in [
        (verbs::ORDER_AUTHORIZE, gpu_booked, 42, gpu_full),
        (RIVAL_WRITE, booked, 5, full),
    ] {
        reserve(
            &mut s,
            line_here,
            verb.clone(),
            effect,
            amount,
            Booking::Probe,
        )
        .unwrap();
        no_room(&mut s, line_here, verb, denied);
    }
    let here = write_ticket(&mut s, RIVAL_WRITE, place(), "rival-ticket-here");
    let there = write_ticket(&mut s, RIVAL_WRITE, elsewhere(), "rival-ticket-elsewhere");
    let mut rival =
        |at, key: &RowKey, effect, body| shortage(&mut s, RIVAL_GUARDS, at, key, effect, body);
    assert!(!rival(place(), &here, booked, scope_launch_body(booked)));
    assert!(rival(place(), &here, full, vec![]));
    // Other packs' or places' rows are indistinguishable from an unrecorded effect.
    for (at, key, effects) in [
        (place(), &here, &[gpu_full, gpu_booked, fresh][..]),
        (
            elsewhere(),
            &there,
            &[full, booked, gpu_full, gpu_booked, fresh][..],
        ),
    ] {
        for &effect in effects {
            assert!(
                rival(at, key, effect, scope_launch_body(effect)),
                "{at:?}: {effect:?}"
            );
            assert!(!rival(at, key, effect, vec![]), "{at:?}: {effect:?}");
        }
    }
    let different = scope_launch_body(id("oracle-different-quoted-effect"));
    assert!(!rival(place(), &here, fresh, different));
}

#[test]
fn must_prove_2_old_vault_accept_upgrade_asks_no_power_or_class_and_runs_plan_v1_ticket() {
    let (mut s, old_model) = old_seats();
    let old_model_body =
        proofs_host::Steered::pinned(old_model.pin(), routing::body(), Default::default());
    let build = std::mem::take(&mut s.v.build);
    s.v.build = build.with_pack(old_model.clone(), old_model_body);
    s.v.reopen();
    s.v.install(&old_model);

    let mut catalogue = Catalogue::for_lead(&mut s, [PLAN_ROLE_KEY.into()]);
    s.pass();

    let (new_gpu, new_talk) = now();
    let (new_build, _) = seats_build(&s.scope, new_gpu, new_talk);
    s.v.build = new_build.with_pack(routing::declaration(), routing::body());
    s.v.reopen();

    let offers = model::OffersAsked {
        bind: model::Bind::Role(PLAN_ROLE_KEY.into()),
        kind: model::CallKind::Generate,
    };
    let activity = talk_forms::ReadLastActivityArgs {
        rooms: vec![s.room],
    };
    for (verb, args) in [
        (verbs::MACHINE_LIST, bytes(&())),
        (routing::verbs::OFFERS, bytes(&offers)),
        (talk::verbs::READ_LAST_ACTIVITY, bytes(&activity)),
    ] {
        let answer = s.v.owner_frame(verb.clone(), frame(args), place());
        assert_eq!(
            denied(answer),
            core_gate::words::NOT_AVAILABLE_HERE,
            "{verb}"
        );
    }

    let changed: BTreeMap<Name, core_pack::Widening> = on_raw_gate(&mut s.v, |gate, _| {
        gate.changed_packs()
            .into_iter()
            .map(|c| (c.pack, c.asks))
            .collect()
    });
    let accept = core_pack::verbs::ACCEPT_UPGRADE;
    for decl in [
        gpu::declaration(),
        routing::declaration(),
        talk::declaration(),
    ] {
        let answer = s.v.owner_frame(
            accept.clone(),
            frame(decl.encode()),
            core_vault::log::log_place(),
        );
        let widening = &changed[&decl.name];
        if let core_gate::types::CallAnswer::Done { output, .. } = &answer {
            let seen: pack_body::CatalogueAnswer = decode(output);
            assert_eq!(seen.widening.as_ref(), Some(widening));
        }
        s.v.done_or_confirmed(answer, &accept);
        assert!(widening.powers.is_empty(), "{:?}", widening.powers);
        assert!(
            widening.setting_classes.is_empty(),
            "{:?}",
            widening.setting_classes
        );
        if decl.name == gpu::PACK {
            let requires = |verb, port, operation| {
                let line = (verb, port, operation);
                assert!(widening.port_calls.contains(&line), "missing {line:?}");
            };
            use ports::{MODEL_CATALOGUE, MODEL_CATALOGUE_FOR_LEAD, TALK_ROOM, TALK_ROOM_STANDING};
            requires(
                verbs::ORDER_AUTHORIZE,
                MODEL_CATALOGUE,
                MODEL_CATALOGUE_FOR_LEAD,
            );
            requires(
                verbs::ORDER_STATUS,
                gate_facts::PORT,
                gate_facts::METER_BOOKING,
            );
            requires(verbs::ORDER_READ, TALK_ROOM, TALK_ROOM_STANDING);
        } else if decl.name == routing::PACK {
            let catalogue = routing::port::CATALOGUE;
            assert_eq!(widening.ports_filled, BTreeSet::from([catalogue]));
            let offers = routing::verbs::CATALOGUE_FOR_LEAD;
            let asks = (offers, gate_facts::PORT, gate_facts::PERSON_SETTING);
            assert_eq!(widening.port_calls, BTreeSet::from([asks]));
        } else if decl.name == talk::PACK {
            assert_eq!(widening.ports_filled, BTreeSet::from([talk::ports::ROOM]));
            assert!(widening.port_calls.is_empty());
        }
    }

    on_raw_gate(&mut s.v, |gate, _| {
        let accepted = [gpu::PACK, routing::PACK, talk::PACK];
        for pending in gate.changed_packs() {
            assert!(
                !accepted.contains(&pending.pack),
                "{} still pending",
                pending.pack
            );
        }
    });

    // No grant or setting changes after the upgrade.
    let job = make_plan_v1_job(&mut s, "plan-v1-ok", &catalogue);
    s.authorize(s.lead, &job);
    let (placed_order, _) = s.redeemed(&job);
    assert_eq!(s.seen(placed_order).order, placed_order);

    let job_changed_offer = make_plan_v1_job(&mut s, "plan-v1-offer-change", &catalogue);
    s.authorize(s.lead, &job_changed_offer);
    catalogue.revise(&mut s.v, "primary", "primary-v2");
    assert_eq!(
        denied(s.redeem(&job_changed_offer, |_| {})),
        words::INVALID_BINDING
    );

    let job_revoked = make_plan_v1_job(&mut s, "plan-v1-revoked-grant", &catalogue);
    s.authorize(s.lead, &job_revoked);
    s.v.take_back(GrantId(s.grant));
    assert_eq!(
        denied(s.redeem(&job_revoked, |_| {})),
        words::INVALID_BINDING
    );
}

#[test]
fn must_prove_3_home_machine_with_only_report_intake_verifies_complete_half_and_other_turns() {
    let mut s = Seats::open();
    set_carry(&mut s.v, s.room, s.lead.person.0);
    s.may(
        Holder::person(s.lead.person),
        &[
            verbs::REPORT_PAGE,
            verbs::REPORT_ACK,
            talk::powers::POST,
            talk::powers::READ,
        ],
    );
    s.may(Holder::person(s.carrier.person), &[talk::powers::POST]);

    // The machine has neither Talk nor memory read access.
    let machine = s.v.this_machine();
    s.may(
        machine,
        &[
            verbs::RESULT_OBSERVE,
            verbs::RESULT_FINISH,
            verbs::REPORT_INTAKE,
        ],
    );

    let (job, order) = s.ordered("home intake order");
    s.pass();
    let end = laboratory::end(words::EXITED, Some(0), 1_500);
    let ev = crate::results::measured(&mut s, &job, order, end, &[("verdict.txt", b"pass")]);
    s.pass();
    crate::results::observed(&mut s, &ev);
    let report = crate::results::finished(&mut s, order, Some(1), "pass").report;
    s.v.machine.later(500);

    use talk_forms::End::{Complete, Incomplete};
    let lead = s.lead.person.0;
    let mut head = None;
    for (who, end, text, expected) in [
        (s.lead, Incomplete, "half", Some(words::REPORT_NOT_READY)),
        (
            s.carrier,
            Complete,
            "someone else",
            Some(words::REPORT_DENIED),
        ),
        (s.lead, Complete, "complete opening", None),
    ] {
        let turn = talk_forms::PostArgs {
            placing: talk_forms::TurnPlacing {
                room: s.room,
                thread: None,
                head,
                answers: None,
                addressed: vec![],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![talk_forms::PartArgs {
                text: text.into(),
                quote: None,
            }],
            end,
            level: None,
        };
        let verb = talk::verbs::TURN_POST;
        let input = at(place(), &turn);
        let posted = s.v.call(Some(who.key), verb.clone(), input, place());
        let (out, receipt) = done(posted, &verb);
        let opening = decode::<talk_forms::Posted>(&out).turn;
        head = Some(opening);
        let intake = ReportIntake {
            report,
            lead,
            opening,
            receipt: receipt.id.0,
        };
        let answer = s.machine(verbs::REPORT_INTAKE, &intake);
        if let Some(word) = expected {
            assert_eq!(denied(answer), word, "{text}");
        } else {
            let _: Id = decode(&done(answer, &verbs::REPORT_INTAKE).0);
        }
    }
}

fn without_talk(scope: &Scope) -> (Build, Declaration) {
    let (stand_in, body) = scope.pack(false, None);
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(gpu::declaration(), gpu::body())
        .with_pack(stand_in.clone(), body);
    (build, stand_in)
}

#[test]
fn when_port_does_not_answer_talk_off_refuses_no_talk_allows_and_model_off_refuses() {
    let disable = |s: &mut Seats, pack: Name| {
        let verb = core_pack::verbs::SWITCH_OFF;
        let off =
            s.v.owner_answer(verb.clone(), &pack, core_vault::log::log_place());
        done(off, &verb);
    };
    for broken in [false, true] {
        let mut s = Seats::open();
        let (_, order) = s.ordered("read before losing talk");
        assert_eq!(s.seen(order).order, order);
        if broken {
            let bad = Value::Map(BTreeMap::from([(
                place_key(&place()),
                Value::Text("malformed".into()),
            )]));
            done(s.v.set_signed(None, talk::keys::CARRY, bad), &setting::SET);
        } else {
            disable(&mut s, talk::PACK);
        }
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
    }

    // A vault that never installed Talk has no room standing to lose.
    let scope = Scope::default();
    let (build, stand_in) = without_talk(&scope);
    let mut v = Vault::open(build);
    for d in [
        pack_tasks::declaration(),
        pack_notes::declaration(),
        gpu::declaration(),
        stand_in,
    ] {
        v.install(&d);
    }
    let mut s = Seats::at_home(v, scope);
    let (_, order) = s.ordered("never installed talk");
    assert_eq!(s.seen(order).order, order);

    let (mut s, catalogue) = Catalogue::open([PLAN_ROLE_KEY.into()]);
    s.pass();
    let job = make_plan_v1_job(&mut s, "model-off", &catalogue);
    s.authorize(s.lead, &job);
    disable(&mut s, routing::PACK);
    assert_eq!(denied(s.redeem(&job, |_| {})), words::INVALID_BINDING);

    // Unlinking Talk cannot restore a former lead, even if the installed version predates talk.room.
    for legacy in [false, true] {
        let mut s = if legacy { old_seats().0 } else { Seats::open() };
        let (_, order) = s.ordered("talk installed but unlinked");
        let successor = s.v.let_in("Successor", None);
        set_carry(&mut s.v, s.room, successor.person.0);
        if legacy {
            s.v.build = without_talk(&s.scope).0;
            s.v.reopen();
            s.v.accept_upgrade(&gpu::declaration());
        } else {
            assert_eq!(
                s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
                words::NO_SUCH_ORDER
            );
            let pin = talk::declaration().pin();
            s.v.build.compiled.retain(|d| d.name != talk::PACK);
            s.v.build.bodies.retain(|b| b.pin() != pin);
        }
        s.v.reopen();
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
        let cancel = CancelArgs {
            order,
            why: words::CANCELLED,
            key: None,
        };
        assert_eq!(
            s.no(s.lead, verbs::ORDER_CANCEL, &cancel),
            words::NO_SUCH_ORDER
        );
    }
}

#[test]
fn gpu_verbs_walk_declares_every_port_operation_it_can_reach() {
    let decl = gpu::declaration();
    let verbs: BTreeMap<_, _> = decl
        .verbs
        .iter()
        .map(|v| (v.name.as_str(), &v.ports))
        .collect();
    let require = |port: Name, op: Name, names: &[&str]| {
        for &name in names {
            let called = verbs[name]
                .iter()
                .any(|p| p.port == port && p.operation == op);
            assert!(called, "{name}: {port} {op}");
        }
    };
    require(
        talk::ports::ROOM,
        talk::ports::ROOM_STANDING,
        &[
            "gpu.order.status",
            "gpu.report.page",
            "gpu.report.intake",
            "gpu.report.ack",
            "gpu.report.handover",
            "gpu.order.authorize",
            "gpu.order.place_bound",
            "gpu.order.read",
            "gpu.order.list",
            "gpu.order.by_key",
            "gpu.order.bound",
            "gpu.order.cancel",
            "gpu.output.read",
            "gpu.result.read",
            "gpu.order.history",
            "gpu.order.note",
            "gpu.card.withdraw",
        ],
    );
    require(
        routing::port::CATALOGUE,
        routing::port::CATALOGUE_FOR_LEAD,
        &["gpu.order.authorize", "gpu.order.place_bound"],
    );
    let facts = |op, names: &[&str]| require(gate_facts::PORT, op, names);
    for op in [gate_facts::METER_BOOKING, gate_facts::METER_SHORTAGE] {
        facts(op, &["gpu.order.status"]);
    }
    facts(
        gate_facts::HOME_IDENTITY,
        &[
            "gpu.report.intake",
            "gpu.result.observe",
            "gpu.result.finish",
            "gpu.order.history",
            "gpu.card.claim",
        ],
    );
    facts(gate_facts::OPENING_INTAKE, &["gpu.report.intake"]);
    facts(
        gate_facts::HOLDS_POWER,
        &[
            "gpu.machine.list",
            "gpu.machine.drained",
            "gpu.machine.clear_incident",
        ],
    );
    facts(
        gate_facts::METER_SETTLEMENT,
        &["gpu.result.observe", "gpu.card.turn"],
    );
    facts(gate_facts::CALL_OUTCOME, &["gpu.result.reconcile"]);
    facts(
        gate_facts::EFFECT_MONEY,
        &["gpu.box.rent", "gpu.loop.place"],
    );
    let gf = gate_facts::port_decl();
    let mf = routing::declaration();
    let tf = talk::declaration();
    assert_eq!(gf.operations.len(), 9);
    assert!(mf.form(&model::names::CATALOGUE_FOR_LEAD_ASK).is_some());
    assert!(mf.form(&model::names::CATALOGUE_FOR_LEAD_ANSWER).is_some());
    assert!(tf.form(&talk_forms::names::ROOM_STANDING_ASK).is_some());
    assert!(tf.form(&talk_forms::names::ROOM_STANDING_ANSWER).is_some());
}
