//! Proves `gate-facts-and-pack-ports-no-side-door`:
//! 1. Another pack (`porch`) declaring `model.catalogue.for_lead`, `talk.room.standing` and
//!    `gate.facts.meter_booking` gets the same answers as `gpu` for the same lead, room and order;
//!    the same body under a verb without those port lines is stopped with
//!    `gate.port_operation_not_declared`; calling `gate.internal.detached_facts` is
//!    `gate.no_such_verb`.
//! 2. Reopening an old vault with the new linked declarations of `gpu`, `model`, and `talk`:
//!    `pack.accept_upgrade` asks NO new power and NO new Setting class (reporting its port lines),
//!    and a real `plan-v1:` ticket is authorized and placed with NO Grant given/changed and NO
//!    Setting written; revoking the lead's Grant or mutating the chosen offer refuses with
//!    `gpu.invalid_binding`.
//! 3. The home machine holding `gpu.report.intake` and NO power to read the room accepts intake
//!    over a complete turn of the lead's, refuses `gpu.report_not_ready` over an incomplete turn,
//!    and refuses `gpu.report_denied` over someone else's turn.
//! 4. Port-off / no-talk / guard-isolation fault cases and a complete verb-table walk for `gpu`.

#![allow(dead_code)]

#[path = "../laboratory/mod.rs"]
mod laboratory;
#[path = "../laboratory/seats.rs"]
mod seats;

use core_gate::Gate;
use core_gate::core_body::part_a::{pack as pack_body, setting};
use core_gate::core_body::part_b::grant;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::{Admission, MachineId, Mode, Quote};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::{CallId, CallReq, ReadState, Times};
use core_grant::{GrantId, Reach};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{Value, place_key};
use core_pack_api::gate_facts::{
    self, CallOutcomeAnswer, CallOutcomeRequest, EffectMoneyAnswer, EffectMoneyRequest,
    HoldsPowerAnswer, HoldsPowerRequest, MeterBookingAnswer, MeterBookingRequest,
    MeterSettlementAnswer, MeterSettlementRequest, MeterShortageAnswer, MeterShortageRequest,
    OpeningIntakeAnswer, OpeningIntakeRequest, PersonSettingAnswer, PersonSettingRequest,
};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortCall, RequestFrame, Undo, VerbDecl, Version,
    read_input,
};
use core_secret::Keystore;
use laboratory::{Before, Scope, bytes, frame, id};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, jobs, keys, kinds, ports, verbs, words};
use pack_model_routing as routing;
use pack_model_routing::forms::{self as model, CatalogueForLeadAnswer, CatalogueForLeadAsk};
use pack_talk as talk;
use pack_talk::forms::{self as talk_forms, CarryStanding, RoomStandingAnswer, RoomStandingAsk};
use proofs_host::{Build, LetIn, Vault, decode, done};
use seats::{Job, Seats, build as seats_build, denied, elsewhere, now, place};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

// ---- Shared test pack `porch` ----

const PORCH: Name = Name::new("porch");
const PORCH_PROBE: Name = Name::new("porch.probe");
const PORCH_UNDECLARED: Name = Name::new("porch.undeclared");
const PORCH_INTERNAL: Name = Name::new("porch.call_internal");
const PORCH_GUARDS: Name = Name::new("porch.guards");
const PORCH_WRITE: Name = Name::new("porch.write");
const PORCH_ROW: Name = Name::new("porch.row");
const PORCH_ROWS_EFFECT: Name = Name::new("porch.rows");
const PORCH_FORM_IN: Name = Name::new("porch.form.in");
const PORCH_FORM_OUT: Name = Name::new("porch.form.out");

#[derive(Clone, Debug, Serialize, Deserialize)]
enum PorchAsk {
    /// Call all three: `model.catalogue.for_lead`, `talk.room.standing`, `gate.facts.meter_booking`.
    AllThree {
        lead: Id,
        grant: Id,
        power: Name,
        room: Id,
        effect: Id,
    },
    /// Call just one of the three (used to verify undeclared-line refusal on each).
    OnlyModel {
        lead: Id,
        grant: Id,
        power: Name,
    },
    OnlyTalk {
        room: Id,
        person: Id,
    },
    OnlyBooking {
        effect: Id,
    },
    /// Call the removed `gate.internal.detached_facts` via `call_verb`.
    CallInternalDetached {
        lead: Id,
        grant: Id,
        place: Place,
    },
    /// Fault/guard probes:
    DirectPersonSetting {
        key: Name,
        person: Id,
        grant: Id,
        power: Name,
    },
    HoldsPower {
        holder: Holder,
        power: Name,
    },
    MeterShortage {
        effect: Id,
        ticket_key: RowKey,
        operation: Name,
        body: Vec<u8>,
    },
    MeterSettlement {
        effect: Id,
    },
    OpeningIntake {
        req: OpeningIntakeRequest,
    },
    EffectMoney {
        effect: Id,
        place: Option<Place>,
    },
    CallOutcome {
        req: CallOutcomeRequest,
    },
    WriteRow {
        key: Id,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PorchThreeAnswers {
    catalogue: CatalogueForLeadAnswer,
    room: RoomStandingAnswer,
    booking: MeterBookingAnswer,
}

fn porch_declaration() -> Declaration {
    let mut d = Declaration::new(PORCH, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let probe = VerbDecl::read(PORCH_PROBE, PORCH_FORM_IN, PORCH_FORM_OUT)
        .calling(routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD)
        .calling(talk::ports::ROOM, talk::ports::ROOM_STANDING)
        .calling(gate_facts::PORT, gate_facts::METER_BOOKING);
    // Same body, NO port lines listed.
    let undeclared = VerbDecl::read(PORCH_UNDECLARED, PORCH_FORM_IN, PORCH_FORM_OUT);
    let call_internal = VerbDecl::read(PORCH_INTERNAL, PORCH_FORM_IN, PORCH_FORM_OUT);
    d.kinds = vec![KindDecl::new(PORCH_ROW, PORCH_ROW, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: PORCH_ROWS_EFFECT,
        guarded: false,
    }];
    let guards = VerbDecl::read(PORCH_GUARDS, PORCH_FORM_IN, PORCH_FORM_OUT)
        .calling(routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD)
        .calling(gate_facts::PORT, gate_facts::PERSON_SETTING)
        .calling(gate_facts::PORT, gate_facts::HOLDS_POWER)
        .calling(gate_facts::PORT, gate_facts::METER_SHORTAGE)
        .calling(gate_facts::PORT, gate_facts::METER_SETTLEMENT)
        .calling(gate_facts::PORT, gate_facts::OPENING_INTAKE)
        .calling(gate_facts::PORT, gate_facts::EFFECT_MONEY)
        .calling(gate_facts::PORT, gate_facts::CALL_OUTCOME);
    let write = VerbDecl::write(
        PORCH_WRITE,
        PORCH_FORM_IN,
        PORCH_FORM_OUT,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[PORCH_ROWS_EFFECT],
    );
    d.verbs = vec![probe, undeclared, call_internal, guards, write];
    d
}

const RIVAL: Name = Name::new("rival");
const RIVAL_GUARDS: Name = Name::new("rival.guards");
const RIVAL_WRITE: Name = Name::new("rival.write");
const RIVAL_ROW: Name = Name::new("rival.row");
const RIVAL_ROWS_EFFECT: Name = Name::new("rival.rows");
const RIVAL_FORM_IN: Name = Name::new("rival.form.in");
const RIVAL_FORM_OUT: Name = Name::new("rival.form.out");

/// A second pack that legitimately reaches `linux-scope.host.launch` via `gpu.scope.launch`,
/// used to test cross-pack and cross-place non-interference on `gate.facts.meter_shortage`.
fn rival_declaration() -> Declaration {
    let mut d = Declaration::new(RIVAL, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RIVAL_ROW, RIVAL_ROW, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: RIVAL_ROWS_EFFECT,
        guarded: false,
    }];
    let guards = VerbDecl::read(RIVAL_GUARDS, RIVAL_FORM_IN, RIVAL_FORM_OUT)
        .calling(gate_facts::PORT, gate_facts::METER_SHORTAGE);
    let write = VerbDecl::write(
        RIVAL_WRITE,
        RIVAL_FORM_IN,
        RIVAL_FORM_OUT,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[RIVAL_ROWS_EFFECT],
    )
    .calling(ports::SCOPE, ports::SCOPE_LAUNCH);
    d.verbs = vec![guards, write];
    d
}

struct PorchBody {
    decl: Declaration,
    row_kind: Name,
}

impl PorchBody {
    fn new() -> Self {
        Self {
            decl: porch_declaration(),
            row_kind: PORCH_ROW,
        }
    }

    fn rival() -> Self {
        Self {
            decl: rival_declaration(),
            row_kind: RIVAL_ROW,
        }
    }
}

impl CompiledBody for PorchBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .decl
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| Refusal::new(Name::new("gate.no_such_verb"), "no such porch verb"))?;
        let read = read_input(verb, &cx.place, input)?;
        let ask: PorchAsk = postcard::from_bytes(&read.args)
            .map_err(|_| Refusal::new(Name::new("gate.input_unreadable"), "bad porch ask"))?;

        let call_model =
            |lead: Id, grant: Id, power: Name| -> Result<CatalogueForLeadAnswer, Refusal> {
                let pc = PortCall::new(routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD)
                    .filled_by(routing::PACK);
                let req = bytes(&CatalogueForLeadAsk { lead, grant, power });
                let ans = core.call_port(&pc, &req, None).answered()?;
                Ok(decode(&ans))
            };
        let call_talk = |room: Id, person: Id| -> Result<RoomStandingAnswer, Refusal> {
            let pc =
                PortCall::new(talk::ports::ROOM, talk::ports::ROOM_STANDING).filled_by(talk::PACK);
            let req = bytes(&RoomStandingAsk { room, person });
            let ans = core.call_port(&pc, &req, None).answered()?;
            Ok(decode(&ans))
        };
        let call_booking = |effect: Id| -> Result<MeterBookingAnswer, Refusal> {
            let pc = PortCall::new(gate_facts::PORT, gate_facts::METER_BOOKING);
            let req = MeterBookingRequest { effect }.encode();
            let ans = core.call_port(&pc, &req, None).answered()?;
            Ok(MeterBookingAnswer::read(&ans).expect("meter booking answer"))
        };

        let output = match ask {
            PorchAsk::AllThree {
                lead,
                grant,
                power,
                room,
                effect,
            } => {
                let catalogue = call_model(lead, grant, power)?;
                let room = call_talk(room, lead)?;
                let booking = call_booking(effect)?;
                bytes(&PorchThreeAnswers {
                    catalogue,
                    room,
                    booking,
                })
            }
            PorchAsk::OnlyModel { lead, grant, power } => bytes(&call_model(lead, grant, power)?),
            PorchAsk::OnlyTalk { room, person } => bytes(&call_talk(room, person)?),
            PorchAsk::OnlyBooking { effect } => bytes(&call_booking(effect)?),
            PorchAsk::CallInternalDetached { lead, grant, place } => {
                let frame = ActInput {
                    args: bytes(&(lead, grant, place)),
                    ..Default::default()
                }
                .encode();
                match core.call_verb(&Name::new("gate.internal.detached_facts"), &frame) {
                    core_pack_api::InnerCall::Done(b) => b,
                    core_pack_api::InnerCall::Refused(r) => return Err(r),
                    _ => return Err(Refusal::new(Name::new("gate.no_such_verb"), "unanswered")),
                }
            }
            PorchAsk::DirectPersonSetting {
                key,
                person,
                grant,
                power,
            } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::PERSON_SETTING);
                let req = PersonSettingRequest {
                    key,
                    person,
                    grant,
                    power,
                }
                .encode();
                let ans = core.call_port(&pc, &req, None).answered()?;
                let decoded = PersonSettingAnswer::read(&ans).expect("person setting answer");
                bytes(&decoded)
            }
            PorchAsk::HoldsPower { holder, power } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::HOLDS_POWER);
                let req = HoldsPowerRequest { holder, power }.encode();
                let ans = core.call_port(&pc, &req, None).answered()?;
                let decoded = HoldsPowerAnswer::read(&ans).expect("holds power answer");
                bytes(&decoded)
            }
            PorchAsk::MeterShortage {
                effect,
                ticket_key,
                operation,
                body,
            } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::METER_SHORTAGE);
                let req = MeterShortageRequest {
                    effect,
                    ticket_key,
                    operation,
                    frame: RequestFrame {
                        host: "linux-scope.host".into(),
                        method: "POST".into(),
                        path: "/scope/launch".into(),
                        body,
                        ..RequestFrame::default()
                    },
                }
                .encode();
                let ans = core.call_port(&pc, &req, None).answered()?;
                let decoded = MeterShortageAnswer::read(&ans).expect("meter shortage answer");
                bytes(&decoded)
            }
            PorchAsk::MeterSettlement { effect } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::METER_SETTLEMENT);
                let req = MeterSettlementRequest { effect }.encode();
                let ans = core.call_port(&pc, &req, None).answered()?;
                let decoded = MeterSettlementAnswer::read(&ans).expect("meter settlement answer");
                bytes(&decoded)
            }
            PorchAsk::OpeningIntake { req } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::OPENING_INTAKE);
                let ans = core.call_port(&pc, &req.encode(), None).answered()?;
                let decoded = OpeningIntakeAnswer::read(&ans).expect("opening intake answer");
                bytes(&decoded)
            }
            PorchAsk::EffectMoney { effect, place } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::EFFECT_MONEY);
                let req = EffectMoneyRequest { effect, place }.encode();
                let ans = core.call_port(&pc, &req, None).answered()?;
                let decoded = EffectMoneyAnswer::read(&ans).expect("effect money answer");
                bytes(&decoded)
            }
            PorchAsk::CallOutcome { req } => {
                let pc = PortCall::new(gate_facts::PORT, gate_facts::CALL_OUTCOME);
                let ans = core.call_port(&pc, &req.encode(), None).answered()?;
                let decoded = CallOutcomeAnswer::read(&ans).expect("call outcome answer");
                bytes(&decoded)
            }
            PorchAsk::WriteRow { key } => {
                let rk = RowKey::by_id(self.row_kind.clone(), key);
                return Ok(Answer {
                    batch: Batch::new().put(Draft::of(
                        rk.clone(),
                        self.row_kind.clone(),
                        cx.place,
                        &key,
                    )),
                    output: bytes(&rk),
                    ..Answer::default()
                });
            }
        };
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

// ---- Shared setup helpers ----

const SECONDS: Name = Name::new("gpu.compute_seconds");
const UNIT_SCOPE_FORM: Name = Name::new("linux-scope.form.unit");
const PLAN_ROLE: &str = "detached";
const PLAN_ROLE_KEY: &str = "detached.easy";
const CEILING_MS: u64 = 120_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct WireUnitSpec {
    entry: String,
    pin: ContentHash,
    inputs: Vec<(String, ContentHash)>,
    tasks: u32,
    grace_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum FrozenExclusion {
    Catalogue(model::PassedOver),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct FrozenSelection {
    role: String,
    person: Id,
    rule_revision: Id,
    revision: Id,
    skips: Vec<(String, FrozenExclusion)>,
    selected: model::OfferAble,
    route: model::OfferRoute,
    auto: String,
    requested: Option<String>,
    effort: Option<String>,
    account: String,
    maximum_ms: u64,
    at: Moment,
}

fn texts(list: &[&str]) -> Value {
    Value::List(list.iter().map(|s| Value::Text((*s).to_string())).collect())
}

fn valid_carry_value(at: Place, room: Id, lead: Id) -> Value {
    let mut handlers = BTreeMap::new();
    let mut job_handler = BTreeMap::new();
    job_handler.insert("via".to_string(), Value::Text("ticket".into()));
    job_handler.insert("accepts".to_string(), texts(&["job"]));
    handlers.insert("job".to_string(), Value::Map(job_handler));

    let mut entry = BTreeMap::new();
    entry.insert("room".to_string(), Value::Text(room.to_hex()));
    entry.insert("lead".to_string(), Value::Text(lead.to_hex()));
    entry.insert("handlers".to_string(), Value::Map(handlers));

    let mut map = BTreeMap::new();
    map.insert(place_key(&at), Value::Map(entry));
    Value::Map(map)
}

fn set_carry(v: &mut Vault, at: Place, room: Id, lead: Id) -> Id {
    let ans = v.set_signed(None, talk::keys::CARRY, valid_carry_value(at, room, lead));
    let (_, receipt) = done(ans, &setting::SET);
    receipt.acts[0].id()
}

fn stock_model_catalogue(v: &mut Vault, offers: &[&str]) -> (Id, BTreeMap<String, Id>) {
    let provider = model::Provider {
        name: "house".into(),
        filler: Name::new("offline"),
        locality: model::Locality::ThirdParty,
        host: Some("house.invalid".into()),
        base_path: "/v1".into(),
        login: Some(model::LoginHandle {
            login: id("login"),
            account: id("account"),
        }),
        codecs: BTreeMap::from([(model::CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: Default::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let _: model::RowsChanged = v.owner(routing::verbs::PROVIDER_PUT, &provider, place());
    for name in offers {
        let m = model::Model {
            id: format!("house/{name}"),
            kinds: vec![model::CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 4096,
            max_output_tokens: 512,
            prices: Default::default(),
            descriptions: [(*name).into(), String::new(), String::new(), String::new()],
            scores: vec![],
            retires_at: None,
            abilities: vec![],
        };
        let _: model::RowsChanged = v.owner(routing::verbs::MODEL_PUT, &m, place());
        put_model_offer(v, name, name);
    }
    let roles = Value::Map(BTreeMap::from([(PLAN_ROLE_KEY.to_string(), texts(offers))]));
    let (_, receipt) = done(v.set(None, routing::keys::ROLES, roles), &setting::SET);
    let rule_revision = receipt.acts[0].id();
    let versions = offer_versions(v);
    (rule_revision, versions)
}

fn put_model_offer(v: &mut Vault, name: &str, wire_model: &str) {
    let offer = model::Offer {
        name: name.into(),
        model: format!("house/{name}"),
        provider: "house".into(),
        wire_model: wire_model.into(),
        kinds: vec![model::CallKind::Generate],
        paid: model::PaidBy::Plan,
    };
    let _: model::RowsChanged = v.owner(routing::verbs::OFFER_PUT, &offer, place());
}

fn offer_versions(v: &mut Vault) -> BTreeMap<String, Id> {
    v.rows_and_reopen()
        .into_iter()
        .filter_map(|(key, row)| {
            let offer: model::OfferRow = (key.table == routing::kinds::OFFER)
                .then(|| row.read_in_form().ok())
                .flatten()?;
            Some((offer.name, row.version()))
        })
        .collect()
}

fn make_plan_v1_job(
    s: &mut Seats,
    tag: &str,
    rule_revision: Id,
    offer_versions: &BTreeMap<String, Id>,
) -> Job {
    let asked = model::OffersAsked {
        bind: model::Bind::Role(PLAN_ROLE_KEY.to_string()),
        kind: model::CallKind::Generate,
    };
    let shown: model::OffersShownOnRoutes = s.call(s.lead, routing::verbs::OFFERS, &asked);
    let selected = shown.offers.able[0].clone();
    let route = shown.routes[0].clone();
    let revision = offer_versions[&selected.offer];
    let skips = shown
        .offers
        .unable
        .iter()
        .map(|p| (p.offer.clone(), FrozenExclusion::Catalogue(p.clone())))
        .collect();
    let selection = FrozenSelection {
        role: PLAN_ROLE.to_string(),
        person: s.lead.person.0,
        rule_revision,
        revision,
        skips,
        selected: selected.clone(),
        route,
        auto: selected.offer.clone(),
        requested: None,
        effort: Some("high".into()),
        account: id("account").to_hex(),
        maximum_ms: CEILING_MS,
        at: Moment(s.v.now()),
    };

    let input_hash = file_hash(tag.as_bytes());
    let entry_name = "bin/run".to_string();
    let input_name = "data.bin".to_string();
    let spec = WireUnitSpec {
        entry: entry_name.clone(),
        pin: ContentHash(file_hash(entry_name.as_bytes())),
        inputs: vec![(input_name.clone(), ContentHash(input_hash))],
        tasks: 1,
        grace_ms: 5_000,
    };
    let machine = s.v.this_machine().id;
    let mut job = s.job_with(s.lead, s.grant, tag, false, |pin| {
        pin.scope_form = UNIT_SCOPE_FORM;
        pin.spec = bytes(&spec);
        pin.args = vec![
            entry_name.clone(),
            input_name.clone(),
            hex::encode(&input_hash),
        ];
        pin.request = Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 128,
            devices: vec![],
            tools: vec![],
            whole_machine: false,
        };
        pin.outputs = vec!["RESULT".into(), "VERDICT".into(), "COMPLETE".into()];
        pin.network = NETWORK_NONE;
        pin.retry_safe = false;
    });
    job.ticket.rule = format!("plan-v1:{}", hex::encode(&bytes(&selection)));
    job.ticket.model = selected.model;
    job.ticket.revision = revision.to_hex();
    job.ticket.difficulty = Difficulty::Easy;
    job.ticket.deliverable = "RESULT".into();
    job.ticket.verdict_file = "VERDICT".into();
    job.ticket.budget = CEILING_MS.div_ceil(1_000);
    job.ticket.recipient = s.lead.person.0;
    job.ticket.entry = entry_name;
    job.ticket.inputs = vec![(input_name, input_hash)];
    job.ticket.order.cutoff_ms = Some(CEILING_MS);
    job.ticket.order.limits = Limits {
        machines: vec![machine],
        devices: vec![],
        ..Default::default()
    };
    job.ticket.order.wishes.machine = Some(machine);
    job.ticket.order.request = None;
    job.ticket.order.rent_from = None;
    job.ticket.order.retry_on = vec![];
    job
}

fn on_raw_gate<R>(v: &mut Vault, act: impl FnOnce(&mut Gate, Times) -> R) -> R {
    let now = Moment(v.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    v.close();
    let keys = Keystore::open(&v.machine.keys()).unwrap();
    let args = OpenArgs::new(StoreAt::Folder(v.machine.data()), keys, times)
        .compiled(v.build.compiled.clone())
        .bodies(v.build.bodies.clone())
        .start(Start::OwnersKey);
    let mut gate = Gate::open_existing(args.into()).unwrap();
    let out = act(&mut gate, times);
    drop(gate);
    v.reopen();
    out
}

fn reserve_compute_booking(s: &mut Seats, line: LineId, effect: Id, seconds: u64) -> Admission {
    let call = CallId::of(&[&effect.to_stored()]);
    let machine = MachineId(s.v.this_machine().id);
    let note = pack_notes::forms::CreateArgs {
        kind: "observation".into(),
        title: "booked compute".into(),
        text: "meter hold".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Default::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let quote = Quote {
        request: IssuerRequest {
            issuer: machine,
            generation: 1,
            hold: HoldRequest {
                line,
                amount: seconds,
                unit: Unit::new(UnitClass::ComputeSeconds, SECONDS),
                held_for: HeldFor::Act(call.0),
            },
        },
        effect,
        client: machine,
        person: s.lead.person.0,
        provider: "home".into(),
        account: "local".into(),
        parents: Vec::new(),
        mode: Mode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: Vec::new(),
    };
    let (lead, device) = (s.lead, s.v.device_keys());
    on_raw_gate(&mut s.v, |gate, times| {
        let challenge = gate.challenge_for(call, times).message();
        let req = CallReq {
            call,
            verb: pack_notes::verbs::CREATE,
            input: frame(bytes(&note)).encode(),
            presented: device.proof(&lead.key, &challenge),
            for_whom: None,
            place: place(),
        };
        let admission = gate.reserve_metered(&req, &quote, times).unwrap();
        done(
            gate.call_metered(req, &quote, &admission, times),
            &pack_notes::verbs::CREATE,
        );
        admission
    })
}

/// Attempts `reserve_metered` under `verb` at `at_place` for `s.lead`, either booking a meter
/// row (`expect_no_room == false`) or persisting a `NoRoom` `budget.fact` row (`expect_no_room == true`).
fn reserve_metered_under(
    s: &mut Seats,
    line: LineId,
    verb: Name,
    at_place: Place,
    effect: Id,
    seconds: u64,
    expect_no_room: bool,
) {
    let tag: &[u8] = if expect_no_room {
        b"no-room"
    } else {
        b"booked"
    };
    let call = CallId::of(&[tag, verb.as_str().as_bytes(), &effect.to_stored()]);
    let machine = MachineId(s.v.this_machine().id);
    let quote = Quote {
        request: IssuerRequest {
            issuer: machine,
            generation: 1,
            hold: HoldRequest {
                line,
                amount: seconds,
                unit: Unit::new(UnitClass::ComputeSeconds, SECONDS),
                held_for: HeldFor::Act(call.0),
            },
        },
        effect,
        client: machine,
        person: s.lead.person.0,
        provider: "home".into(),
        account: "local".into(),
        parents: Vec::new(),
        mode: Mode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: Vec::new(),
    };
    let (lead, device) = (s.lead, s.v.device_keys());
    on_raw_gate(&mut s.v, |gate, times| {
        let challenge = gate.challenge_for(call, times).message();
        let req = CallReq {
            call,
            verb,
            input: frame(Vec::new()).encode(),
            presented: device.proof(&lead.key, &challenge),
            for_whom: None,
            place: at_place,
        };
        let res = gate.reserve_metered(&req, &quote, times);
        if expect_no_room {
            assert_eq!(res.unwrap_err().word.as_str(), "gate.meter_no_room");
        } else {
            res.unwrap();
        }
    });
}

/// Persists a genuine `NoRoom` `budget.fact` row for `gpu`'s `effect` at `place()` by attempting
/// an over-cap `reserve_metered` under `gpu.order.authorize`.
fn record_gpu_no_room(s: &mut Seats, line: LineId, effect: Id, seconds: u64) {
    reserve_metered_under(
        s,
        line,
        verbs::ORDER_AUTHORIZE,
        place(),
        effect,
        seconds,
        true,
    );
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
    amount: u64,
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
        operation.is_some_and(|op| op.as_str() == "linux-scope.host.launch")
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
        if operation.map(Name::as_str) != Some("linux-scope.host.launch") {
            return Err(Refusal::new(
                Name::new("gate.meter_unavailable"),
                "unexpected operation",
            ));
        }
        let req_frame = RequestFrame::read(request)
            .ok_or_else(|| Refusal::new(Name::new("gate.meter_unavailable"), "frame unreadable"))?;
        let ask: ScopeLaunch = postcard::from_bytes(&req_frame.body)
            .map_err(|_| Refusal::new(Name::new("gate.meter_unavailable"), "launch unreadable"))?;
        let line_id = *self
            .lines
            .get(&place)
            .ok_or_else(|| Refusal::new(Name::new("gate.meter_unavailable"), "line missing"))?;
        let line_row = core_line::read_line(&read.snapshot, &line_id)
            .ok_or_else(|| Refusal::new(Name::new("gate.meter_unavailable"), "line missing"))?;
        Ok(Quote {
            request: IssuerRequest {
                issuer: line_row.issuer,
                generation: line_row.generation,
                hold: HoldRequest {
                    line: line_id,
                    amount: self.amount,
                    unit: line_row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: ask.key,
            client: line_row.issuer,
            person,
            provider: "home".into(),
            account: "local".into(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: Vec::new(),
        })
    }
}

fn strip_to_old_declarations() -> (Declaration, Declaration, Declaration) {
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
    old_model.version = Version::new(0, 0, 9);
    old_model
        .ports_offered
        .retain(|p| p.name != routing::port::CATALOGUE);
    old_model
        .ports_filled
        .retain(|p| *p != routing::port::CATALOGUE);
    old_model
        .verbs
        .retain(|v| v.name != routing::verbs::CATALOGUE_FOR_LEAD);
    old_model.forms.clear();

    let mut old_talk = talk::declaration();
    old_talk.version = Version::new(0, 0, 9);
    old_talk
        .ports_offered
        .retain(|p| p.name != talk::ports::ROOM);
    old_talk.ports_filled.retain(|p| *p != talk::ports::ROOM);
    old_talk
        .verbs
        .retain(|v| v.name != talk::verbs::ROOM_STANDING);
    old_talk.forms.clear();

    (old_gpu, old_model, old_talk)
}

// ---- MUST PROVE 1 ----

#[test]
fn must_prove_1_porch_gets_same_answers_as_gpu_undeclared_stops_and_gate_internal_is_no_such_verb()
{
    let mut s = Seats::open();
    let build =
        s.v.build
            .clone()
            .with_pack(routing::declaration(), routing::body())
            .with_pack(porch_declaration(), PorchBody::new());
    s.v.build = build;
    s.v.reopen();
    s.v.install(&routing::declaration());
    s.v.install(&porch_declaration());

    // Give lead a Grant for porch and status powers (s.grant already authorizes gpu.order.authorize).
    let porch_grant = s.v.give_with_line_maxima(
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
        BTreeMap::new(),
    );
    s.may(pack_holder(&gpu::PACK), &[routing::verbs::OFFERS]);
    let machine = s.v.this_machine();
    s.may(machine, &[PORCH_GUARDS]);
    s.scope
        .tell(machine.id, |facts| facts.scopes.push(UNIT_SCOPE_FORM));

    let (rule_revision, offer_vers) = stock_model_catalogue(&mut s.v, &["primary", "backup"]);
    // Set a per-person `model.agent.models` value for the lead (signed by the lead).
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
        Some(s.lead.key.clone()),
        routing::keys::AGENT_MODELS,
        core_pack_api::decls::setting::SettingPlace::Person(s.lead.person.0),
        texts(&["house/primary"]),
    );
    done(agent_models_set, &setting::SET);

    let carry_act = set_carry(&mut s.v, place(), s.room, s.lead.person.0);

    // Place a gpu order and create a real ComputeSeconds meter booking on its placement key.
    let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
    let line = s.v.open_line_with_cap(s.lead.person, unit, place(), 100);
    let (job, order) = s.ordered("porch same order");
    for pass in [jobs::LOOP_SERVE, jobs::LOOP_PLACE] {
        let _: PassReport = s.v.owner(pass, &(), place());
    }
    let placement_key = s.seen(order).placements[0].1.key;
    let admission = reserve_compute_booking(&mut s, line, placement_key, 42);
    s.pass();

    // Ask gpu via `gpu.order.status` as the lead (uses talk.room.standing and gate.facts.meter_booking).
    let gpu_status: OrderStatusSeen = s.call(s.lead, verbs::ORDER_STATUS, &OrderRef { order });
    assert_eq!(gpu_status.reservation, Some(admission.lease.hold.0));
    assert_eq!(gpu_status.maximum, Some(42));

    // Ask porch on the SAME lead, room and order (same placement key).
    let porch_out: PorchThreeAnswers = s.call(
        s.lead,
        PORCH_PROBE,
        &PorchAsk::AllThree {
            lead: s.lead.person.0,
            grant: porch_grant.0,
            power: PORCH_PROBE,
            room: s.room,
            effect: placement_key,
        },
    );

    // 1. model.catalogue.for_lead answer matches live catalogue facts.
    let facts = porch_out
        .catalogue
        .facts
        .as_ref()
        .expect("standing grant returns catalogue facts");
    assert_eq!(facts.rule_revision, Some(rule_revision));
    assert_eq!(facts.agent_models, vec!["house/primary".to_string()]);
    let seen_offers: BTreeMap<String, Id> = facts
        .offers
        .iter()
        .map(|row| {
            let decoded: model::OfferRow = core_pack_api::rows::form::decode(&row.body).unwrap();
            (decoded.name, row.version)
        })
        .collect();
    assert_eq!(seen_offers, offer_vers);
    assert_eq!(facts.providers.len(), 1);
    assert_eq!(facts.models.len(), 2);
    // And gpu accepts a real `plan-v1:` ticket built from the exact catalogue facts porch saw.
    let gpu_plan_job = make_plan_v1_job(
        &mut s,
        "porch-gpu-same-catalogue",
        facts.rule_revision.unwrap(),
        &seen_offers,
    );
    s.authorize(s.lead, &gpu_plan_job);

    // 2. talk.room.standing answer matches what gpu admitted the lead under.
    assert!(porch_out.room.in_room);
    assert_eq!(
        porch_out.room.carry,
        CarryStanding::Good {
            act: carry_act,
            room: s.room,
            lead: s.lead.person.0,
        }
    );

    // 3. gate.facts.meter_booking answer matches gpu.order.status identically.
    let booking = porch_out.booking.held.expect("porch sees the same booking");
    assert_eq!(Some(booking.hold), gpu_status.reservation);
    assert_eq!(Some(booking.booked_seconds), gpu_status.maximum);

    // Same body under `porch.undeclared` (no port lines declared) is stopped with
    // `gate.port_operation_not_declared` for each of the three operations.
    for undeclared_ask in [
        PorchAsk::OnlyModel {
            lead: s.lead.person.0,
            grant: porch_grant.0,
            power: PORCH_UNDECLARED,
        },
        PorchAsk::OnlyTalk {
            room: s.room,
            person: s.lead.person.0,
        },
        PorchAsk::OnlyBooking {
            effect: placement_key,
        },
    ] {
        let word = s.no(s.lead, PORCH_UNDECLARED, &undeclared_ask);
        assert_eq!(word, core_gate::effect::words::OPERATION_NOT_DECLARED);
    }

    // Calling `gate.internal.detached_facts` via `call_verb` is `gate.no_such_verb`.
    let internal_word = s.no(
        s.lead,
        PORCH_INTERNAL,
        &PorchAsk::CallInternalDetached {
            lead: s.lead.person.0,
            grant: porch_grant.0,
            place: place(),
        },
    );
    assert_eq!(internal_word, core_gate::words::NO_SUCH_VERB);

    // ---- Guard checks on gate.facts and model.catalogue ----

    // `model.catalogue.for_lead` refuses when `porch` asks with a power of `gpu` (not `porch`).
    assert_eq!(
        s.no(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::OnlyModel {
                lead: s.lead.person.0,
                grant: porch_grant.0,
                power: verbs::ORDER_AUTHORIZE,
            }
        ),
        core_gate::words::NO_SUCH_VERB
    );

    // `gate.facts.person_setting` called directly (not inside a fill) is refused.
    assert_eq!(
        s.no(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::DirectPersonSetting {
                key: routing::keys::ROLES,
                person: s.lead.person.0,
                grant: porch_grant.0,
                power: PORCH_GUARDS,
            }
        ),
        core_gate::words::NO_SUCH_VERB
    );

    // `gate.facts.holds_power` refuses a power not under the asking pack's own name,
    // and answers truthfully for its own power (with empty role table).
    assert_eq!(
        s.no(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::HoldsPower {
                holder: Holder::person(s.lead.person),
                power: verbs::MACHINE_LIST,
            }
        ),
        core_gate::words::NO_SUCH_VERB
    );
    let own_power: HoldsPowerAnswer = s.call(
        s.lead,
        PORCH_GUARDS,
        &PorchAsk::HoldsPower {
            holder: Holder::person(s.lead.person),
            power: PORCH_PROBE,
        },
    );
    assert!(own_power.holds);

    // `gate.facts.meter_shortage`: exercise BOTH a persisted `NoRoom` `budget.fact` row for gpu's
    // effect AND a live metered outside port / exhausted cap path, proving:
    //  1. gpu itself returns `short == true` (reported as `gpu.cap_full` by `gpu.order.status`),
    //  2. porch returns `short == false` in all three attack variants (gpu's ticket_key, dummy
    //     ticket_key + empty body, porch's own valid row key at place()), and
    //  3. a different `Place` returns `short == false` too.
    let ticket_key_of = |ticket_id: Id| {
        RowKey::new(
            kinds::TICKET,
            [
                core_pack_api::rows::form::encode(&place())
                    .unwrap()
                    .as_slice(),
                b"/",
                ticket_id.to_stored().as_slice(),
            ]
            .concat(),
        )
    };
    let launch_op = Name::new("linux-scope.host.launch");
    let dummy_ticket = RowKey::by_id(kinds::TICKET, id("dummy-ticket"));
    let _ = &job;

    // (A) Persisted `NoRoom` `budget.fact` row for a real unbooked placed gpu order.
    let (job_no_room, order_no_room) = s.ordered("shortage-budget-fact");
    let _: PassReport = s.v.owner(jobs::LOOP_PLACE, &(), place());
    let placement_no_room = s.seen(order_no_room).placements[0].1.key;
    let ticket_no_room = ticket_key_of(job_no_room.ticket.ticket);
    // Remaining room on `line` is 58 (cap 100 - 42 held), so 80 triggers `gate.meter_no_room`.
    record_gpu_no_room(&mut s, line, placement_no_room, 80);

    // 1a. gpu itself querying `gate.facts.meter_shortage` via `gpu.order.status` observes `short == true`.
    let status_no_room: OrderStatusSeen = s.call(
        s.lead,
        verbs::ORDER_STATUS,
        &OrderRef {
            order: order_no_room,
        },
    );
    assert_eq!(status_no_room.reason, Some(words::CAP_FULL));
    assert_eq!(
        status_no_room.blocker.as_ref().map(|b| b.word.clone()),
        Some(words::CAP_FULL)
    );

    // Create porch's own valid rows at `place()` and at `elsewhere()` authored directly by s.lead.
    let porch_row_here: RowKey = s.call(
        s.lead,
        PORCH_WRITE,
        &PorchAsk::WriteRow {
            key: id("porch-own-row-here"),
        },
    );
    s.v.give(
        Holder::person(s.lead.person),
        None,
        &[PORCH_GUARDS, PORCH_WRITE],
        Reach::At(elsewhere()),
    );
    let porch_row_elsewhere: RowKey = s.v.done_by(
        Some(s.lead.key),
        PORCH_WRITE,
        &PorchAsk::WriteRow {
            key: id("porch-own-row-elsewhere"),
        },
        elsewhere(),
    );

    // 2a. porch attack variants against gpu's persisted `NoRoom` `budget.fact` row:
    for (label, tk, body) in [
        ("gpu ticket_key", ticket_no_room.clone(), vec![1, 2, 3]),
        (
            "dummy ticket_key + empty body",
            dummy_ticket.clone(),
            Vec::new(),
        ),
        (
            "porch own valid row + empty body",
            porch_row_here.clone(),
            Vec::new(),
        ),
        (
            "porch own valid row + body",
            porch_row_here.clone(),
            vec![1, 2, 3],
        ),
    ] {
        let ans: MeterShortageAnswer = s.call(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::MeterShortage {
                effect: placement_no_room,
                ticket_key: tk,
                operation: launch_op.clone(),
                body,
            },
        );
        assert!(
            !ans.short,
            "porch must not probe gpu's NoRoom budget.fact ({label})"
        );
    }

    // 3a. Different Place (`elsewhere()`) returns `short == false` too.
    for (label, tk) in [
        ("elsewhere + gpu ticket_key", ticket_no_room.clone()),
        ("elsewhere + dummy ticket_key", dummy_ticket.clone()),
        ("elsewhere + porch row", porch_row_elsewhere.clone()),
    ] {
        let ans: MeterShortageAnswer = s.v.done_by(
            Some(s.lead.key),
            PORCH_GUARDS,
            &PorchAsk::MeterShortage {
                effect: placement_no_room,
                ticket_key: tk,
                operation: launch_op.clone(),
                body: Vec::new(),
            },
            elsewhere(),
        );
        assert!(
            !ans.short,
            "different place must not probe gpu's NoRoom budget.fact ({label})"
        );
    }

    // (B) Live metered outside port / exhausted cap path (NO `budget.fact` row for `placement_live`).
    // `stand_in` declares `(linux-scope.host, linux-scope.host.launch)` on `stand-in.launch`, so
    // `gpu` reaches `linux-scope.host.launch` transitively through `gpu.scope.launch`, while
    // `porch` cannot reach it.
    let quote_calls = Arc::new(AtomicUsize::new(0));
    s.v.build = s.v.build.clone().with_outside(
        Name::new("linux-scope.host"),
        Arc::new(MeteredLaunchPort {
            lines: BTreeMap::from([(place(), line)]),
            amount: 80,
            quote_calls: quote_calls.clone(),
        }),
    );
    s.v.reopen();

    let (job_live, order_live) = s.ordered("shortage-live-cap");
    let _: PassReport = s.v.owner(jobs::LOOP_PLACE, &(), place());
    let placement_live = s.seen(order_live).placements[0].1.key;
    let ticket_live = ticket_key_of(job_live.ticket.ticket);

    // 1b. gpu itself querying `gate.facts.meter_shortage` via `gpu.order.status` hits the live
    //     metered outside port / exhausted cap and observes `short == true` (`gpu.cap_full`).
    let status_live: OrderStatusSeen =
        s.call(s.lead, verbs::ORDER_STATUS, &OrderRef { order: order_live });
    assert_eq!(status_live.reason, Some(words::CAP_FULL));
    assert_eq!(
        status_live.blocker.as_ref().map(|b| b.word.clone()),
        Some(words::CAP_FULL)
    );
    assert!(
        quote_calls.load(Ordering::SeqCst) > 0,
        "gpu live probe must reach MeteredLaunchPort::meter_quote"
    );

    // Valid ScopeLaunch body that MeteredLaunchPort quotes at 80 (> 58 remaining room).
    let live_launch_body = scope_launch_body(placement_live);

    // 2b. porch is stopped in ALL live-path attack variants — including with porch's OWN valid row
    //     `porch_row_here` + live launch body — and never reaches `port.meter_quote` / `hold_as`.
    quote_calls.store(0, Ordering::SeqCst);
    for (label, effect, tk, body) in [
        (
            "live + gpu ticket_key",
            placement_live,
            ticket_live.clone(),
            live_launch_body.clone(),
        ),
        (
            "live + dummy ticket_key + empty body",
            placement_live,
            dummy_ticket.clone(),
            Vec::new(),
        ),
        (
            "live + dummy ticket_key + launch body",
            placement_live,
            dummy_ticket.clone(),
            live_launch_body.clone(),
        ),
        (
            "live + porch own valid row + launch body",
            placement_live,
            porch_row_here.clone(),
            live_launch_body.clone(),
        ),
        (
            "NoRoom fact + porch row + launch body (must not fall through to outside port)",
            placement_no_room,
            porch_row_here.clone(),
            scope_launch_body(placement_no_room),
        ),
    ] {
        let ans: MeterShortageAnswer = s.call(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::MeterShortage {
                effect,
                ticket_key: tk,
                operation: launch_op.clone(),
                body,
            },
        );
        assert!(!ans.short, "porch must not probe shortage ({label})");
    }
    assert_eq!(
        quote_calls.load(Ordering::SeqCst),
        0,
        "porch must never reach port.meter_quote"
    );

    // 3b. Different Place (`elsewhere()`) returns `short == false` on the live metered path too.
    for (label, tk) in [
        ("elsewhere + gpu ticket_key", ticket_live),
        ("elsewhere + porch row", porch_row_elsewhere),
    ] {
        let elsewhere_live: MeterShortageAnswer = s.v.done_by(
            Some(s.lead.key),
            PORCH_GUARDS,
            &PorchAsk::MeterShortage {
                effect: placement_live,
                ticket_key: tk,
                operation: launch_op.clone(),
                body: live_launch_body.clone(),
            },
            elsewhere(),
        );
        assert!(
            !elsewhere_live.short,
            "different place must not probe shortage ({label})"
        );
    }
    assert_eq!(quote_calls.load(Ordering::SeqCst), 0);

    // `gate.facts.meter_settlement` and `gate.facts.opening_intake` refuse non-machine callers.
    assert_eq!(
        s.no(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::MeterSettlement {
                effect: placement_key
            }
        ),
        core_gate::words::NO_SUCH_VERB
    );
    let intake_req = OpeningIntakeRequest {
        conversation: id("conv"),
        turn: id("turn"),
        author: s.lead.person.0,
        room_id: s.room,
        verb: PORCH_PROBE, // NOT a verb of the conversation keeper (`talk`)
        receipt: id("rcpt"),
        published_at: Moment(0),
    };
    assert_eq!(
        s.no(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::OpeningIntake {
                req: intake_req.clone()
            }
        ),
        core_gate::words::NO_SUCH_VERB
    );
    // Even from the local machine, a verb NOT owned by the conversation keeper is refused.
    assert_eq!(
        denied(s.machine(PORCH_GUARDS, &PorchAsk::OpeningIntake { req: intake_req })),
        core_gate::words::NO_SUCH_VERB
    );

    // `gate.facts.effect_money` refuses a non-pack act asking about another place.
    assert_eq!(
        s.no(
            s.lead,
            PORCH_GUARDS,
            &PorchAsk::EffectMoney {
                effect: placement_key,
                place: Some(elsewhere()),
            }
        ),
        core_gate::words::NO_SUCH_VERB
    );

    // `gate.facts.call_outcome` succeeds for a direct caller about its own act.
    let outcome: CallOutcomeAnswer = s.call(
        s.lead,
        PORCH_GUARDS,
        &PorchAsk::CallOutcome {
            req: CallOutcomeRequest {
                call_name: "no-such-named-call".into(),
                verb: PORCH_PROBE,
                input_frame: vec![],
                changed_table: kinds::ORDER,
                changed_prefix: vec![],
            },
        },
    );
    assert_eq!(outcome, CallOutcomeAnswer::NotFound);
}

#[test]
fn meter_shortage_fails_closed_when_no_pack_declares_outside_launch() {
    // Open seats with a `stand_in` that does NOT declare `(linux-scope.host, linux-scope.host.launch)`,
    // so NO installed pack in the vault declares that outside operation (`!any_declarer`).
    let mut s = Seats::open_without_launch_host();
    s.v.build =
        s.v.build
            .clone()
            .with_pack(porch_declaration(), PorchBody::new());
    s.v.reopen();
    s.v.install(&porch_declaration());
    s.v.give(
        Holder::person(s.lead.person),
        None,
        &[verbs::ORDER_STATUS, PORCH_GUARDS, PORCH_WRITE],
        Reach::At(place()),
    );
    set_carry(&mut s.v, place(), s.room, s.lead.person.0);
    let machine = s.v.this_machine();
    s.scope
        .tell(machine.id, |facts| facts.scopes.push(UNIT_SCOPE_FORM));

    let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
    let line = s.v.open_line_with_cap(s.lead.person, unit, place(), 50);
    let quote_calls = Arc::new(AtomicUsize::new(0));
    s.v.build = s.v.build.clone().with_outside(
        Name::new("linux-scope.host"),
        Arc::new(MeteredLaunchPort {
            lines: BTreeMap::from([(place(), line)]),
            amount: 80,
            quote_calls: quote_calls.clone(),
        }),
    );
    s.v.reopen();

    let (_, order_live) = s.ordered("undeclared-live-cap");
    for pass in [jobs::LOOP_SERVE, jobs::LOOP_PLACE] {
        let _: PassReport = s.v.owner(pass, &(), place());
    }
    let placement_live = s.seen(order_live).placements[0].1.key;
    quote_calls.store(0, Ordering::SeqCst);

    let porch_row_here: RowKey = s.call(
        s.lead,
        PORCH_WRITE,
        &PorchAsk::WriteRow {
            key: id("porch-undeclared-here"),
        },
    );
    let launch_op = Name::new("linux-scope.host.launch");
    let live_launch_body = scope_launch_body(placement_live);

    // Unrelated pack (`porch`) with its own valid row + live launch body fails closed (`short == false`)
    // and never reaches `port.meter_quote` / `core_line::hold_as`.
    let porch_ans: MeterShortageAnswer = s.call(
        s.lead,
        PORCH_GUARDS,
        &PorchAsk::MeterShortage {
            effect: placement_live,
            ticket_key: porch_row_here,
            operation: launch_op,
            body: live_launch_body,
        },
    );
    assert!(!porch_ans.short);
    assert_eq!(
        quote_calls.load(Ordering::SeqCst),
        0,
        "when no pack declares linux-scope.host.launch, porch must never reach port.meter_quote"
    );

    // `gpu` itself also fails closed when no installed filler declares `linux-scope.host.launch`.
    let gpu_status: OrderStatusSeen =
        s.call(s.lead, verbs::ORDER_STATUS, &OrderRef { order: order_live });
    assert_ne!(gpu_status.reason, Some(words::CAP_FULL));
    assert_eq!(quote_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn meter_shortage_has_no_cross_pack_or_cross_place_oracle_and_enforces_quote_effect() {
    // `Seats::open()` installs `stand_in` declaring `(linux-scope.host, linux-scope.host.launch)`.
    // Install `rival`, which declares calling `(gpu.scope, gpu.scope.launch)` so it legitimately
    // reaches `linux-scope.host.launch` alongside `gpu`.
    let mut s = Seats::open();
    s.v.build =
        s.v.build
            .clone()
            .with_pack(rival_declaration(), PorchBody::rival());
    s.v.reopen();
    s.v.install(&rival_declaration());

    for at_place in [place(), elsewhere()] {
        s.v.give(
            Holder::person(s.lead.person),
            None,
            &[RIVAL_GUARDS, RIVAL_WRITE],
            Reach::At(at_place),
        );
    }

    let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
    let line_here =
        s.v.open_line_with_cap(s.lead.person, unit.clone(), place(), 100);
    let line_elsewhere = s.v.open_line_with_cap(s.lead.person, unit, elsewhere(), 50);
    let quote_calls = Arc::new(AtomicUsize::new(0));
    s.v.build = s.v.build.clone().with_outside(
        Name::new("linux-scope.host"),
        Arc::new(MeteredLaunchPort {
            lines: BTreeMap::from([(place(), line_here), (elsewhere(), line_elsewhere)]),
            amount: 80,
            quote_calls,
        }),
    );
    s.v.reopen();

    // Persist at `place()`:
    // 1. A `gpu`-owned booked `meter` row (42s held out of 100, leaving 58 < 80).
    let gpu_booked_effect = id("oracle-gpu-booked");
    reserve_metered_under(
        &mut s,
        line_here,
        verbs::ORDER_AUTHORIZE,
        place(),
        gpu_booked_effect,
        42,
        false,
    );
    // 2. A `gpu`-owned `NoRoom` `budget.fact` row (80 > 58 remaining).
    let gpu_no_room_effect = id("oracle-gpu-no-room");
    record_gpu_no_room(&mut s, line_here, gpu_no_room_effect, 80);
    // 3. A `rival`-owned booked `meter` row at `place()` (5s held, leaving 53 < 80).
    let rival_booked_here = id("oracle-rival-booked-here");
    reserve_metered_under(
        &mut s,
        line_here,
        RIVAL_WRITE,
        place(),
        rival_booked_here,
        5,
        false,
    );
    // 4. A `rival`-owned `NoRoom` `budget.fact` row at `place()` (80 > 53 remaining).
    let rival_no_room_here = id("oracle-rival-no-room-here");
    reserve_metered_under(
        &mut s,
        line_here,
        RIVAL_WRITE,
        place(),
        rival_no_room_here,
        80,
        true,
    );
    let fresh_effect = id("oracle-fresh-unrecorded");

    let rival_row_here: RowKey = s.call(
        s.lead,
        RIVAL_WRITE,
        &PorchAsk::WriteRow {
            key: id("rival-ticket-here"),
        },
    );
    let rival_row_elsewhere: RowKey = s.v.done_by(
        Some(s.lead.key),
        RIVAL_WRITE,
        &PorchAsk::WriteRow {
            key: id("rival-ticket-elsewhere"),
        },
        elsewhere(),
    );
    let launch_op = Name::new("linux-scope.host.launch");

    let ask_rival = |s: &mut Seats, at_place: Place, tk: &RowKey, effect: Id, body: Vec<u8>| {
        let ans: MeterShortageAnswer = s.v.done_by(
            Some(s.lead.key),
            RIVAL_GUARDS,
            &PorchAsk::MeterShortage {
                effect,
                ticket_key: tk.clone(),
                operation: launch_op.clone(),
                body,
            },
            at_place,
        );
        ans.short
    };

    // Own records at `place()`: rival's own booked meter row returns `false`; rival's own NoRoom
    // fact returns `true` even with an empty body.
    assert!(!ask_rival(
        &mut s,
        place(),
        &rival_row_here,
        rival_booked_here,
        scope_launch_body(rival_booked_here),
    ));
    assert!(ask_rival(
        &mut s,
        place(),
        &rival_row_here,
        rival_no_room_here,
        Vec::new(),
    ));

    // Cross-pack zero oracle at `place()`: `rival` gets identical `short` answers across `gpu`'s
    // `NoRoom` fact, `gpu`'s booked `meter` row, and a fresh unrecorded effect.
    let cross_pack_live: Vec<bool> = [gpu_no_room_effect, gpu_booked_effect, fresh_effect]
        .into_iter()
        .map(|eff| {
            ask_rival(
                &mut s,
                place(),
                &rival_row_here,
                eff,
                scope_launch_body(eff),
            )
        })
        .collect();
    assert_eq!(cross_pack_live, vec![true, true, true]);

    let cross_pack_empty: Vec<bool> = [gpu_no_room_effect, gpu_booked_effect, fresh_effect]
        .into_iter()
        .map(|eff| ask_rival(&mut s, place(), &rival_row_here, eff, Vec::new()))
        .collect();
    assert_eq!(cross_pack_empty, vec![false, false, false]);

    // Cross-place zero oracle at `elsewhere()`: `rival` gets identical `short` answers across
    // `place()`'s `NoRoom` facts (both rival's own and gpu's), `place()`'s booked `meter` rows
    // (both rival's own and gpu's), and a fresh unrecorded effect.
    let cross_place_effects = [
        rival_no_room_here,
        rival_booked_here,
        gpu_no_room_effect,
        gpu_booked_effect,
        fresh_effect,
    ];
    let cross_place_live: Vec<bool> = cross_place_effects
        .into_iter()
        .map(|eff| {
            ask_rival(
                &mut s,
                elsewhere(),
                &rival_row_elsewhere,
                eff,
                scope_launch_body(eff),
            )
        })
        .collect();
    assert_eq!(cross_place_live, vec![true, true, true, true, true]);

    let cross_place_empty: Vec<bool> = cross_place_effects
        .into_iter()
        .map(|eff| ask_rival(&mut s, elsewhere(), &rival_row_elsewhere, eff, Vec::new()))
        .collect();
    assert_eq!(cross_place_empty, vec![false, false, false, false, false]);

    // Mismatched `quote.effect != effect` returns `short == false`.
    assert!(!ask_rival(
        &mut s,
        place(),
        &rival_row_here,
        fresh_effect,
        scope_launch_body(id("oracle-different-quoted-effect")),
    ));
}

// ---- MUST PROVE 2 ----

#[test]
fn must_prove_2_old_vault_accept_upgrade_asks_no_power_or_class_and_runs_plan_v1_ticket() {
    let (old_gpu, old_model, old_talk) = strip_to_old_declarations();
    let old_gpu_pack = (
        old_gpu.clone(),
        Arc::new(Before(old_gpu.clone(), gpu::body())) as Arc<dyn CompiledBody + Send + Sync>,
    );
    let old_talk_pack = (
        old_talk.clone(),
        Arc::new(Before(old_talk.clone(), talk::body())) as Arc<dyn CompiledBody + Send + Sync>,
    );
    let old_model_body = Before(old_model.clone(), routing::body());

    // Open an old vault with old gpu, old talk, and old model declarations.
    let mut s = Seats::of(old_gpu_pack, old_talk_pack);
    let old_build =
        s.v.build
            .clone()
            .with_pack(old_model.clone(), old_model_body);
    s.v.build = old_build;
    s.v.reopen();
    s.v.install(&old_model);

    // Old vault setup BEFORE upgrade: stock the model catalogue and grant ONLY pre-upgrade powers.
    for who in [pack_holder(&gpu::PACK), Holder::person(s.lead.person)] {
        s.may(who, &[routing::verbs::OFFERS]);
    }
    let machine = s.v.this_machine().id;
    s.scope
        .tell(machine, |facts| facts.scopes.push(UNIT_SCOPE_FORM));
    let (rule_revision, offer_vers) = stock_model_catalogue(&mut s.v, &["primary", "backup"]);
    s.pass();

    // Reopen the old vault with the NEW linked declarations of gpu, model, and talk.
    let (new_gpu, new_talk) = now();
    let (new_build, _) = seats_build(&s.scope, new_gpu, new_talk);
    s.v.build = new_build.with_pack(routing::declaration(), routing::body());
    s.v.reopen();

    // (a) Before pack.accept_upgrade, gpu, model, and talk answer gate.not_available_here.
    assert_eq!(
        denied(s.v.owner_answer(verbs::MACHINE_LIST, &(), place())),
        core_gate::words::NOT_AVAILABLE_HERE
    );
    assert_eq!(
        denied(s.v.owner_answer(
            routing::verbs::OFFERS,
            &model::OffersAsked {
                bind: model::Bind::Role(PLAN_ROLE_KEY.into()),
                kind: model::CallKind::Generate,
            },
            place(),
        )),
        core_gate::words::NOT_AVAILABLE_HERE
    );
    assert_eq!(
        denied(s.v.owner_answer(
            talk::verbs::READ_LAST_ACTIVITY,
            &talk_forms::ReadLastActivityArgs {
                rooms: vec![s.room],
            },
            place(),
        )),
        core_gate::words::NOT_AVAILABLE_HERE
    );

    // (b) Check changed_packs() and run pack.accept_upgrade for gpu, model, and talk.
    // NO answer names a new power or a new Setting class in what it asks.
    let changed: BTreeMap<Name, core_pack::Widening> = on_raw_gate(&mut s.v, |gate, _| {
        gate.changed_packs()
            .into_iter()
            .map(|c| (c.pack, c.asks))
            .collect()
    });
    assert!(changed.contains_key(&gpu::PACK));
    assert!(changed.contains_key(&routing::PACK));
    assert!(changed.contains_key(&talk::PACK));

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
        let widening = match answer {
            core_gate::types::CallAnswer::Done { output, receipt } => {
                assert_eq!(receipt.verb, accept);
                let seen: pack_body::CatalogueAnswer = decode(&output);
                seen.widening.expect("upgrade produces a widening summary")
            }
            held => {
                s.v.done_or_confirmed(held, &accept);
                changed[&decl.name].clone()
            }
        };
        assert_eq!(widening, changed[&decl.name]);
        assert!(
            widening.powers.is_empty(),
            "{} must ask no new powers, got {:?}",
            decl.name,
            widening.powers
        );
        assert!(
            widening.setting_classes.is_empty(),
            "{} must ask no new setting classes, got {:?}",
            decl.name,
            widening.setting_classes
        );
        if decl.name == gpu::PACK {
            assert!(
                !widening.port_calls.is_empty(),
                "gpu names its new port lines"
            );
            assert!(widening.port_calls.contains(&(
                verbs::ORDER_AUTHORIZE,
                ports::MODEL_CATALOGUE,
                ports::MODEL_CATALOGUE_FOR_LEAD,
            )));
            assert!(widening.port_calls.contains(&(
                verbs::ORDER_STATUS,
                gate_facts::PORT,
                gate_facts::METER_BOOKING,
            )));
            assert!(widening.port_calls.contains(&(
                verbs::ORDER_READ,
                ports::TALK_ROOM,
                ports::TALK_ROOM_STANDING,
            )));
        } else if decl.name == routing::PACK {
            assert_eq!(
                widening.ports_filled,
                BTreeSet::from([routing::port::CATALOGUE])
            );
            assert_eq!(
                widening.port_calls,
                BTreeSet::from([(
                    routing::verbs::CATALOGUE_FOR_LEAD,
                    gate_facts::PORT,
                    gate_facts::PERSON_SETTING,
                )])
            );
        } else if decl.name == talk::PACK {
            assert_eq!(widening.ports_filled, BTreeSet::from([talk::ports::ROOM]));
            assert!(widening.port_calls.is_empty());
        }
    }

    // (c) With NO Grant given or changed and NO Setting written (default `gpu.models.filled_by = model`
    // and `gpu.room.filled_by = talk`), authorize and place a real `plan-v1:` ticket!
    let job_ok = make_plan_v1_job(&mut s, "plan-v1-ok", rule_revision, &offer_vers);
    s.authorize(s.lead, &job_ok);
    let (placed_order, _) = s.redeemed(&job_ok);
    assert_eq!(s.seen(placed_order).order, placed_order);

    // Authorize a second `plan-v1:` ticket, then change the chosen offer's row -> refused with
    // today's word (`gpu.invalid_binding`).
    let job_changed_offer =
        make_plan_v1_job(&mut s, "plan-v1-offer-change", rule_revision, &offer_vers);
    s.authorize(s.lead, &job_changed_offer);
    put_model_offer(&mut s.v, "primary", "primary-v2");
    assert_eq!(
        denied(s.redeem(&job_changed_offer, |_| {})),
        words::INVALID_BINDING
    );

    // Authorize a third `plan-v1:` ticket under the updated offer version, then revoke the lead's
    // Grant -> refused with today's word (`gpu.invalid_binding`).
    let updated_vers = offer_versions(&mut s.v);
    let job_revoked = make_plan_v1_job(
        &mut s,
        "plan-v1-revoked-grant",
        rule_revision,
        &updated_vers,
    );
    s.authorize(s.lead, &job_revoked);
    let revoke = s.v.owner_answer(
        grant::TAKE_BACK,
        &grant::TakeBack {
            grant: GrantId(s.grant),
        },
        core_vault::log::log_place(),
    );
    s.v.done_or_confirmed(revoke, &grant::TAKE_BACK);
    assert_eq!(
        denied(s.redeem(&job_revoked, |_| {})),
        words::INVALID_BINDING
    );
}

// ---- MUST PROVE 3 ----

#[test]
fn must_prove_3_home_machine_with_only_report_intake_verifies_complete_half_and_other_turns() {
    let mut s = Seats::open();
    let _carry_act = set_carry(&mut s.v, place(), s.room, s.lead.person.0);

    // Lead and carrier may post to the room; lead has report powers.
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

    // The home machine holds ONLY result observe/finish + `gpu.report.intake` — NO `talk.read`,
    // NO `memory.read`, NO power to read the room!
    let machine = s.v.this_machine();
    s.may(
        machine,
        &[
            verbs::RESULT_OBSERVE,
            verbs::RESULT_FINISH,
            verbs::REPORT_INTAKE,
        ],
    );

    // Run an order to completion and finish it so a report exists.
    let (job, order) = s.ordered("home intake order");
    s.pass();
    let placement = s.seen(order).placements[0].1.clone();
    let end = End {
        cause: words::EXITED,
        occupied_ms: 1_500,
        exit: Some(0),
        checkpoint: None,
    };
    let outputs = s.scope.ended(
        placement.machine,
        placement.key,
        end.clone(),
        &[("verdict.txt", b"pass")],
    );
    s.pass();
    let attempt = s.seen(order).attempts[0].1.clone();
    let ev = EndEvidence {
        attempt: AttemptRef { order, n: 1 },
        key: placement.key,
        machine: placement.machine,
        devices: placement.devices,
        start: attempt.started_at,
        empty: Moment(attempt.started_at.0 + 1_500),
        end,
        evidence: id("intake-ev"),
        evaluated_model: job.ticket.model.clone(),
        worker_model: None,
        outputs,
        charge: None,
    };
    done(
        s.machine(verbs::RESULT_OBSERVE, &ev),
        &verbs::RESULT_OBSERVE,
    );
    let record: ResultRecord = decode(
        &done(
            s.machine(
                verbs::RESULT_FINISH,
                &Finish {
                    order,
                    last: Some(1),
                    verdict: "pass".into(),
                },
            ),
            &verbs::RESULT_FINISH,
        )
        .0,
    );
    s.v.machine.later(500);

    let post_turn = |s: &mut Seats,
                     who: LetIn,
                     head: Option<Id>,
                     end: talk_forms::End,
                     text: &str|
     -> (Id, Id) {
        let args = talk_forms::PostArgs {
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
        let input = ActInput {
            place: Some(place()),
            args: bytes(&args),
            ..ActInput::default()
        };
        let (out, receipt) = done(
            s.v.call(
                Some(who.key.clone()),
                talk::verbs::TURN_POST,
                input,
                place(),
            ),
            &talk::verbs::TURN_POST,
        );
        let posted: talk_forms::Posted = decode(&out);
        (posted.turn, receipt.id.0)
    };

    // 1. Half turn (End::Incomplete) by the lead -> `gpu.report_not_ready`.
    let lead = s.lead;
    let carrier = s.carrier;
    let (half_turn, half_receipt) =
        post_turn(&mut s, lead, None, talk_forms::End::Incomplete, "half");
    assert_eq!(
        denied(s.machine(
            verbs::REPORT_INTAKE,
            &ReportIntake {
                report: record.report,
                lead: s.lead.person.0,
                opening: half_turn,
                receipt: half_receipt,
            },
        )),
        words::REPORT_NOT_READY
    );

    // 2. Complete turn by somebody else (the carrier) -> `gpu.report_denied`.
    let (other_turn, other_receipt) = post_turn(
        &mut s,
        carrier,
        Some(half_turn),
        talk_forms::End::Complete,
        "someone else",
    );
    assert_eq!(
        denied(s.machine(
            verbs::REPORT_INTAKE,
            &ReportIntake {
                report: record.report,
                lead: s.lead.person.0,
                opening: other_turn,
                receipt: other_receipt,
            },
        )),
        words::REPORT_DENIED
    );

    // 3. Complete turn by the lead -> home machine takes the report in!
    let (good_turn, good_receipt) = post_turn(
        &mut s,
        lead,
        Some(other_turn),
        talk_forms::End::Complete,
        "complete opening",
    );
    let (out, _) = done(
        s.machine(
            verbs::REPORT_INTAKE,
            &ReportIntake {
                report: record.report,
                lead: s.lead.person.0,
                opening: good_turn,
                receipt: good_receipt,
            },
        ),
        &verbs::REPORT_INTAKE,
    );
    let _intake_act: Id = decode(&out);
}

// ---- When the port does not answer & carry edge cases ----

#[test]
fn when_port_does_not_answer_talk_off_refuses_no_talk_allows_and_model_off_refuses() {
    // 1. Talk installed and switched off: NO, never the older fallback in reports.rs:177!
    {
        let mut s = Seats::open();
        let (_, order) = s.ordered("talk switched off");
        // While talk is on and no carry is set, lead can read its bound order.
        let _: OrderSeen = s.call(s.lead, verbs::ORDER_READ, &OrderRef { order });
        // Switch talk OFF.
        let off = s.v.owner_answer(
            core_pack::verbs::SWITCH_OFF,
            &talk::PACK,
            core_vault::log::log_place(),
        );
        done(off, &core_pack::verbs::SWITCH_OFF);
        // Lead must now be DENIED (never let in by the old fallback!).
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
    }

    // 2. Talk installed with `talk.carry` set to a bad / malformed stored value:
    //    `CarryStanding::Invalid` (NOT `NotSet`), so lead is denied!
    {
        let mut s = Seats::open();
        let (_, order) = s.ordered("carry invalid");
        let bad_carry = Value::Map(BTreeMap::from([(
            place_key(&place()),
            Value::Text("malformed".into()),
        )]));
        done(
            s.v.set_signed(None, talk::keys::CARRY, bad_carry),
            &setting::SET,
        );
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
    }

    // 3. No talk pack in the vault at all: no carry is set, so lead can read its bound order as today.
    {
        let scope = Scope::default();
        let (stand_in, stand_in_body) = scope.pack(false, None);
        let build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(gpu::declaration(), gpu::body())
            .with_pack(stand_in.clone(), stand_in_body);
        let mut v = Vault::open(build);
        for decl in [
            pack_tasks::declaration(),
            pack_notes::declaration(),
            gpu::declaration(),
            stand_in,
        ] {
            v.install(&decl);
        }
        v.never_ask_for_reversible_work();
        let machine = v.this_machine();
        scope.known().home = Some(machine.id);
        laboratory::serving(&mut v);
        let reads = [
            powers::READ,
            pack_tasks::verbs::GET,
            pack_tasks::verbs::BRIEF,
        ];
        let reach = Reach::At(place());
        v.give(pack_holder(&gpu::PACK), None, &reads, reach);
        let (lead, carrier) = (v.let_in("Lead", None), v.let_in("Carrier", None));
        let grant = seats::lead_grant(&mut v, lead);
        let intake_powers = [
            powers::READ,
            pack_tasks::verbs::GET,
            pack_tasks::verbs::BRIEF,
            verbs::ORDER_PLACE_BOUND,
            verbs::ORDER_BY_KEY,
            pack_tasks::verbs::ACCEPT,
        ];
        let intake = v.grant(Holder::person(carrier.person), None, &intake_powers, reach);
        let room = v.make_room(place(), &[lead.person, carrier.person]);
        let mut s = Seats {
            v,
            scope,
            lead,
            carrier,
            room,
            grant,
            intake,
        };
        let (_, order) = s.ordered("no talk in vault");
        let seen: OrderSeen = s.call(s.lead, verbs::ORDER_READ, &OrderRef { order });
        assert_eq!(seen.order, order);
    }

    // 4. Model pack switched off: placing a `plan-v1:` ticket is refused.
    {
        let mut s = Seats::open();
        let build =
            s.v.build
                .clone()
                .with_pack(routing::declaration(), routing::body());
        s.v.build = build;
        s.v.reopen();
        s.v.install(&routing::declaration());
        for who in [pack_holder(&gpu::PACK), Holder::person(s.lead.person)] {
            s.may(who, &[routing::verbs::OFFERS]);
        }
        let machine = s.v.this_machine().id;
        s.scope
            .tell(machine, |facts| facts.scopes.push(UNIT_SCOPE_FORM));
        let (rule_revision, offer_vers) = stock_model_catalogue(&mut s.v, &["primary", "backup"]);
        s.pass();
        let job = make_plan_v1_job(&mut s, "model-off", rule_revision, &offer_vers);
        s.authorize(s.lead, &job);
        let off = s.v.owner_answer(
            core_pack::verbs::SWITCH_OFF,
            &routing::PACK,
            core_vault::log::log_place(),
        );
        done(off, &core_pack::verbs::SWITCH_OFF);
        assert_eq!(denied(s.redeem(&job, |_| {})), words::INVALID_BINDING);
    }

    // 5. Talk installed & active (with carry moved on to a successor lead), but talk's body is NOT
    //    linked on this machine (`VerbBody::NotHere` -> `gate.not_available_here`): bound reads and
    //    actions by the original lead MUST REFUSE (never fall back to `!handed_over`!).
    {
        let mut s = Seats::open();
        let (_, order) = s.ordered("talk body not linked here");
        let successor = s.v.let_in("Successor", None);
        set_carry(&mut s.v, place(), s.room, successor.person.0);
        // While talk is linked, displaced lead is refused.
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
        // Unlink talk from the host build while leaving talk installed & active in the vault.
        let talk_pin = talk::declaration().pin();
        s.v.build.compiled.retain(|d| d.name != talk::PACK);
        s.v.build.bodies.retain(|b| b.pin() != talk_pin);
        s.v.reopen();
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
        assert_eq!(
            s.no(
                s.lead,
                verbs::ORDER_CANCEL,
                &CancelArgs {
                    order,
                    why: words::CANCELLED,
                    key: None,
                },
            ),
            words::NO_SUCH_ORDER
        );
    }

    // 6. Talk installed in the vault WITHOUT `talk.room` declared (older pre-`talk.room`
    //    declaration, left out on open so `tables.ports.get("talk.room")` is `None` ->
    //    `gate.not_available_here`): bound reads and actions by the original lead MUST REFUSE
    //    (never fall back to `!handed_over`!).
    {
        let (old_gpu, _, old_talk) = strip_to_old_declarations();
        let old_gpu_pack = (
            old_gpu.clone(),
            Arc::new(Before(old_gpu, gpu::body())) as Arc<dyn CompiledBody + Send + Sync>,
        );
        let old_talk_pack = (
            old_talk.clone(),
            Arc::new(Before(old_talk, talk::body())) as Arc<dyn CompiledBody + Send + Sync>,
        );
        let mut s = Seats::of(old_gpu_pack, old_talk_pack);
        let (_, order) = s.ordered("talk installed without talk.room");
        let successor = s.v.let_in("Successor", None);
        set_carry(&mut s.v, place(), s.room, successor.person.0);
        // Reopen with new `gpu` (which calls `talk.room.standing`) and WITHOUT `talk` in the
        // build, then accept `gpu`'s upgrade. `old_talk` stays installed in the vault without
        // `talk.room`, so it is left out on open (`tables.ports.get("talk.room") == None`,
        // catalogue row exists -> `gate.not_available_here`) -> MUST REFUSE!
        let (stand_in, stand_in_body) = s.scope.pack(false, None);
        s.v.build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(gpu::declaration(), gpu::body())
            .with_pack(stand_in, stand_in_body);
        s.v.reopen();
        s.v.accept_upgrade(&gpu::declaration());
        s.v.reopen();
        assert_eq!(
            s.no(s.lead, verbs::ORDER_READ, &OrderRef { order }),
            words::NO_SUCH_ORDER
        );
        assert_eq!(
            s.no(
                s.lead,
                verbs::ORDER_CANCEL,
                &CancelArgs {
                    order,
                    why: words::CANCELLED,
                    key: None,
                },
            ),
            words::NO_SUCH_ORDER
        );
    }
}

// ---- Complete verb-table walk for gpu ----

#[test]
fn gpu_verbs_walk_declares_every_port_operation_it_can_reach() {
    let decl = gpu::declaration();
    let by_name: BTreeMap<Name, BTreeSet<(Name, Name)>> = decl
        .verbs
        .iter()
        .map(|v| {
            (
                v.name.clone(),
                v.ports
                    .iter()
                    .map(|c| (c.port.clone(), c.operation.clone()))
                    .collect(),
            )
        })
        .collect();

    let expected: &[(&str, &[(Name, Name)])] = &[
        // reports.rs
        (
            "gpu.order.status",
            &[
                (talk::ports::ROOM, talk::ports::ROOM_STANDING),
                (gate_facts::PORT, gate_facts::METER_BOOKING),
                (gate_facts::PORT, gate_facts::METER_SHORTAGE),
            ],
        ),
        (
            "gpu.report.page",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.report.intake",
            &[
                (talk::ports::ROOM, talk::ports::ROOM_STANDING),
                (gate_facts::PORT, gate_facts::HOME_IDENTITY),
                (gate_facts::PORT, gate_facts::OPENING_INTAKE),
            ],
        ),
        (
            "gpu.report.ack",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.report.handover",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        // orders.rs + orders/lane_kind.rs + detached.rs
        (
            "gpu.order.authorize",
            &[
                (routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD),
                (talk::ports::ROOM, talk::ports::ROOM_STANDING),
            ],
        ),
        (
            "gpu.order.place_bound",
            &[
                (routing::port::CATALOGUE, routing::port::CATALOGUE_FOR_LEAD),
                (talk::ports::ROOM, talk::ports::ROOM_STANDING),
            ],
        ),
        (
            "gpu.order.read",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.order.list",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.order.by_key",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.order.bound",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.order.cancel",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.output.read",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.machine.list",
            &[(gate_facts::PORT, gate_facts::HOLDS_POWER)],
        ),
        // results.rs
        (
            "gpu.result.observe",
            &[
                (gate_facts::PORT, gate_facts::HOME_IDENTITY),
                (gate_facts::PORT, gate_facts::METER_SETTLEMENT),
            ],
        ),
        (
            "gpu.result.finish",
            &[(gate_facts::PORT, gate_facts::HOME_IDENTITY)],
        ),
        (
            "gpu.result.read",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.result.reconcile",
            &[(gate_facts::PORT, gate_facts::CALL_OUTCOME)],
        ),
        // fleet/history.rs
        (
            "gpu.order.history",
            &[
                (gate_facts::PORT, gate_facts::HOME_IDENTITY),
                (talk::ports::ROOM, talk::ports::ROOM_STANDING),
            ],
        ),
        (
            "gpu.order.note",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        // fleet/switch.rs
        (
            "gpu.machine.drained",
            &[(gate_facts::PORT, gate_facts::HOLDS_POWER)],
        ),
        (
            "gpu.machine.clear_incident",
            &[(gate_facts::PORT, gate_facts::HOLDS_POWER)],
        ),
        // renting/claim.rs + placing.rs
        (
            "gpu.box.rent",
            &[(gate_facts::PORT, gate_facts::EFFECT_MONEY)],
        ),
        (
            "gpu.loop.place",
            &[(gate_facts::PORT, gate_facts::EFFECT_MONEY)],
        ),
        // fleet/card.rs + fleet/card/floor.rs
        (
            "gpu.card.claim",
            &[(gate_facts::PORT, gate_facts::HOME_IDENTITY)],
        ),
        (
            "gpu.card.withdraw",
            &[(talk::ports::ROOM, talk::ports::ROOM_STANDING)],
        ),
        (
            "gpu.card.turn",
            &[(gate_facts::PORT, gate_facts::METER_SETTLEMENT)],
        ),
    ];

    for (verb_str, required) in expected {
        let verb = Name::new(verb_str);
        let declared = by_name
            .get(&verb)
            .unwrap_or_else(|| panic!("expected gpu verb {verb} to be declared"));
        for line in *required {
            assert!(
                declared.contains(line),
                "gpu verb {verb} must list port line {} {}",
                line.0,
                line.1
            );
        }
    }

    // Verify all declared forms of `gate.facts`, `model.catalogue`, and `talk.room` validate cleanly.
    let gf = gate_facts::port_decl();
    let mf = routing::declaration();
    let tf = talk::declaration();
    assert_eq!(gf.operations.len(), 9);
    assert!(mf.form(&model::names::CATALOGUE_FOR_LEAD_ASK).is_some());
    assert!(mf.form(&model::names::CATALOGUE_FOR_LEAD_ANSWER).is_some());
    assert!(tf.form(&talk_forms::names::ROOM_STANDING_ASK).is_some());
    assert!(tf.form(&talk_forms::names::ROOM_STANDING_ANSWER).is_some());
}
